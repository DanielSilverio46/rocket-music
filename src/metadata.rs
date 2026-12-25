//! Identifica uma música baixada no MusicBrainz e grava os dados e a capa no MP3.
//! O título do vídeo não tem formato fixo, então cada pedaço dele é testado como
//! nome da música e como artista. Só vale um resultado em que os dois conferem:
//! na dúvida, é melhor o usuário preencher do que gravar dados errados.

use std::{collections::BTreeSet, io::Cursor, path::Path, thread, time::Duration};

use id3::{
    Tag, TagLike, Version,
    frame::{ExtendedText, Picture, PictureType, UniqueFileIdentifier},
};
use image::ImageFormat;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

const SEARCH: &str = "https://musicbrainz.org/ws/2/recording";
const COVERS: &str = "https://coverartarchive.org";
/// O MusicBrainz exige que o programa se identifique.
const AGENT: &str = "mp3-tagger/1.0";
/// Ele também pede no máximo uma busca por segundo.
const PAUSE: Duration = Duration::from_millis(1100);
/// Com o servidor cheio, ele recusa pedidos ao acaso e pede para insistir.
const BUSY_TRIES: usize = 14;
/// Sem conexão, insistir não adianta.
const OFFLINE_TRIES: usize = 2;
/// Quantos lançamentos testar até achar um com capa.
const COVER_TRIES: usize = 5;
/// Diferenças de duração, em segundos: a mesma gravação, e o máximo aceito num
/// clipe, que costuma ter cenas a mais.
const SAME_LENGTH: f64 = 10.0;
const CLIP_LENGTH: f64 = 90.0;

/// O que o yt-dlp informa sobre o vídeo.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Video {
    pub title: String,
    pub track: Option<String>,
    pub artist: Option<String>,
    pub channel: Option<String>,
    pub duration: Option<f64>,
}

/// O que vai para as etiquetas do MP3. O que não se sabe fica vazio.
#[derive(Default, Clone, Debug)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    album: String,
    album_artist: String,
    date: String,
    track: Option<u32>,
    tracks: Option<u32>,
    disc: Option<u32>,
    recording_id: String,
    artist_id: String,
    release_id: String,
    group_id: String,
}

// Resposta do MusicBrainz.

#[derive(Deserialize)]
struct Answer {
    recordings: Vec<Recording>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "kebab-case", default)]
struct Recording {
    id: String,
    title: String,
    /// Em milissegundos.
    length: Option<f64>,
    disambiguation: Option<String>,
    artist_credit: Vec<Credit>,
    releases: Vec<Release>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Credit {
    name: String,
    joinphrase: Option<String>,
    artist: Artist,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Artist {
    id: String,
    name: String,
    aliases: Vec<Alias>,
}

#[derive(Deserialize, Clone, Default)]
struct Alias {
    name: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "kebab-case", default)]
struct Release {
    id: String,
    title: String,
    status: Option<String>,
    date: Option<String>,
    artist_credit: Vec<Credit>,
    release_group: Group,
    media: Vec<Medium>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "kebab-case", default)]
struct Group {
    id: String,
    primary_type: Option<String>,
    secondary_types: Vec<String>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "kebab-case", default)]
struct Medium {
    position: Option<u32>,
    track_count: Option<u32>,
    /// Quantas faixas vêm antes desta no disco.
    track_offset: Option<u32>,
}

// Comparação de nomes.

/// Minúsculas, sem acentos nem pontuação.
fn normalize(text: &str) -> String {
    let plain: String = text
        .nfkd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .nfc()
        .filter(|c| !matches!(c, '\'' | '’' | '`'))
        .flat_map(char::to_lowercase)
        .collect();
    plain
        .replace('&', " and ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compara nomes já normalizados, por palavras inteiras. Em japonês e chinês não há espaços.
fn contains(text: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    format!(" {text} ").contains(&format!(" {name} "))
        || (!name.is_ascii() && text.contains(name))
        || text.replace(' ', "") == name.replace(' ', "")
}

/// Palavras que descrevem o vídeo, não a música.
fn is_noise(word: &str) -> bool {
    const WORDS: [&str; 34] = [
        "official", "oficial", "video", "videoclipe", "clipe", "clip", "audio", "lyric", "lyrics",
        "letra", "legendado", "legendas", "traducao", "mv", "pv", "m", "v", "hd", "hq", "4k", "uhd",
        "visualizer", "visualiser", "remaster", "remastered", "remasterizado", "music", "no",
        "copyright", "free", "full", "song", "with", "high",
    ];
    WORDS.contains(&word)
}

/// "Official Video", "Remastered 2011". Só números pode ser o nome da música.
fn all_noise(text: &str) -> bool {
    let text = normalize(text);
    let number = |w: &str| w.chars().all(|c| c.is_ascii_digit());
    text.split(' ').any(is_noise) && text.split(' ').all(|w| is_noise(w) || number(w))
}

/// Palavras que indicam outra versão da música: precisam ser as mesmas dos dois lados.
fn versions(text: &str) -> BTreeSet<&'static str> {
    normalize(text)
        .split(' ')
        .filter_map(|word| {
            Some(match word {
                "live" | "vivo" => "live",
                "remix" | "remixed" => "remix",
                "cover" | "covers" => "cover",
                "acoustic" | "acustico" | "acustica" => "acoustic",
                "instrumental" => "instrumental",
                "karaoke" => "karaoke",
                "nightcore" => "nightcore",
                "slowed" => "slowed",
                "sped" => "sped",
                "reverb" => "reverb",
                "8d" => "8d",
                "hour" | "hours" | "hora" | "horas" => "hour",
                "loop" | "looped" => "loop",
                "extended" | "extendido" | "estendido" => "extended",
                "demo" => "demo",
                "mashup" => "mashup",
                "mix" => "mix",
                "edit" => "edit",
                _ => return None,
            })
        })
        .collect()
}

/// Separa o texto do que está entre parênteses ou colchetes.
fn brackets(text: &str) -> (String, Vec<String>) {
    let (mut outside, mut inside) = (String::new(), Vec::new());
    let mut open: Option<String> = None;
    for c in text.chars() {
        match c {
            '(' | '[' | '【' | '（' if open.is_none() => open = Some(String::new()),
            ')' | ']' | '】' | '）' if open.is_some() => {
                inside.extend(open.take());
                outside.push(' ');
            }
            _ => open.as_mut().unwrap_or(&mut outside).push(c),
        }
    }
    inside.extend(open);
    (outside, inside)
}

/// Tira os parênteses que só descrevem o vídeo.
fn without_noise(text: &str) -> String {
    let mut clean = text.to_owned();
    for noise in brackets(text).1.iter().filter(|t| all_noise(t)) {
        for (open, close) in [('(', ')'), ('[', ']'), ('【', '】'), ('（', '）')] {
            clean = clean.replace(&format!("{open}{noise}{close}"), " ");
        }
    }
    clean
}

/// Tira o "feat. Fulano" do fim.
fn without_guests(text: &str) -> &str {
    let lower = text.to_ascii_lowercase();
    [" feat. ", " feat ", " ft. ", " ft ", " featuring "]
        .iter()
        .filter_map(|mark| lower.find(mark))
        .min()
        .map_or(text, |at| &text[..at])
}

/// Os pedaços de um título que podem ser o nome da música ou o artista.
fn pieces(title: &str) -> Vec<String> {
    let mut split = title.to_owned();
    for mark in [
        " - ", " – ", " — ", " | ", "｜", ": ", " / ", " // ", "「", "」", "『", "』", "“", "”", "\"",
    ] {
        split = split.replace(mark, "\n");
    }
    let mut found: Vec<String> = Vec::new();
    let mut push = |text: &str| {
        let text = without_guests(text).split_whitespace().collect::<Vec<_>>().join(" ");
        let known = |f: &String| normalize(f) == normalize(&text);
        if !normalize(&text).is_empty() && !all_noise(&text) && !found.iter().any(known) {
            found.push(text);
        }
    };
    for piece in split.lines() {
        let (outside, inside) = brackets(piece);
        let inside: Vec<_> = inside.iter().filter(|t| !all_noise(t)).collect();
        push(&outside);
        // "Música Official Video", sem parênteses.
        let words: Vec<&str> = outside.split_whitespace().collect();
        let end = words.iter().rposition(|w| !is_noise(&normalize(w)));
        push(&words[..end.map_or(0, |e| e + 1)].join(" "));
        if !inside.is_empty() {
            // "(I Can't Get No) Satisfaction": o parêntese faz parte do nome.
            let mut whole = without_noise(piece);
            for mark in ['(', ')', '[', ']', '【', '】', '（', '）'] {
                whole = whole.replace(mark, " ");
            }
            push(&whole);
        }
        inside.into_iter().for_each(|t| push(t));
    }
    found.truncate(8);
    found
}

/// Nome do artista a partir do canal: "QueenVEVO", "Queen - Topic", "Queen Official".
fn channel_artist(channel: &str) -> String {
    let mut name = channel.trim();
    for end in [" - Topic", "VEVO", " Official", " Oficial", " Music"] {
        name = name.strip_suffix(end).unwrap_or(name).trim_end();
    }
    if !channel.trim_end().ends_with("VEVO") {
        return name.to_owned();
    }
    let mut spaced = String::new();
    let mut before = ' ';
    for c in name.chars() {
        if before.is_lowercase() && c.is_uppercase() {
            spaced.push(' ');
        }
        spaced.push(c);
        before = c;
    }
    spaced
}

/// Nome sugerido para o usuário: o título do vídeo sem "(Official Video)" e afins.
pub fn suggestion(video: &Video) -> String {
    let name = without_noise(video.track.as_ref().unwrap_or(&video.title));
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// O que o vídeo permite procurar.
struct Clues {
    titles: Vec<String>,
    artists: Vec<String>,
    versions: BTreeSet<&'static str>,
    duration: Option<f64>,
}

impl Clues {
    fn new(video: &Video) -> Self {
        let mut titles = video.track.as_deref().map(pieces).unwrap_or_default();
        titles.extend(pieces(&video.title));
        let mut artists = Vec::new();
        if let Some(artist) = &video.artist {
            artists.push(artist.clone());
            artists.extend(artist.split(", ").map(str::to_owned));
        }
        artists.extend(pieces(&video.title));
        artists.extend(video.channel.as_deref().map(channel_artist));
        for list in [&mut titles, &mut artists] {
            let mut seen = BTreeSet::new();
            list.retain(|t| seen.insert(normalize(t)));
        }
        Self {
            titles,
            artists,
            versions: versions(&format!("{} {}", video.title, video.track.as_deref().unwrap_or(""))),
            duration: video.duration.filter(|d| *d > 0.0),
        }
    }

    /// Diferença de duração em segundos, quando as duas são conhecidas.
    fn gap(&self, recording: &Recording) -> Option<f64> {
        Some((self.duration? - recording.length? / 1000.0).abs())
    }

    /// O pedaço do vídeo que é o nome desta gravação, se for a mesma versão.
    fn title_of(&self, recording: &Recording) -> Option<&String> {
        let text = format!(
            "{} {} {}",
            recording.title,
            recording.disambiguation.as_deref().unwrap_or(""),
            credit(&recording.artist_credit),
        );
        let name = normalize(&recording.title);
        self.titles
            .iter()
            .find(|t| normalize(t) == name)
            .filter(|_| versions(&text) == self.versions)
    }

    fn same_artist(&self, recording: &Recording) -> bool {
        let Some(title) = self.title_of(recording) else {
            return false;
        };
        let mut names = vec![normalize(&credit(&recording.artist_credit))];
        for c in &recording.artist_credit {
            names.push(normalize(&c.name));
            names.push(normalize(&c.artist.name));
            names.extend(c.artist.aliases.iter().map(|a| normalize(&a.name)));
        }
        self.gap(recording).is_none_or(|gap| gap <= CLIP_LENGTH)
            && self.artists.iter().filter(|a| *a != title).any(|artist| {
                let artist = normalize(artist);
                names.iter().any(|name| contains(&artist, name))
            })
    }

    /// Trilhas de jogos e filmes: o vídeo traz o nome da obra, e não o do artista.
    fn same_soundtrack(&self, recording: &Recording, release: &Release) -> bool {
        let Some(title) = self.title_of(recording) else {
            return false;
        };
        let album = normalize(&release.title);
        let is = |kind: &str| release.release_group.secondary_types.iter().any(|t| t == kind);
        is("Soundtrack")
            && !is("Remix")
            && self.gap(recording).is_some_and(|gap| gap <= SAME_LENGTH)
            && self.works().iter().any(|work| {
                *work != normalize(title) && format!("{album} ").starts_with(&format!("{work} "))
            })
    }

    /// Nomes de obras, sem "OST" e parecidos.
    fn works(&self) -> Vec<String> {
        let drop = ["ost", "soundtrack", "original", "game", "bgm", "o", "s", "t"];
        self.titles
            .iter()
            .map(|t| {
                let text = normalize(t);
                let words = text.split(' ').filter(|w| !drop.contains(w) && !w.is_empty());
                words.collect::<Vec<_>>().join(" ")
            })
            .filter(|t| t.chars().count() > 2)
            .collect()
    }
}

fn credit(credits: &[Credit]) -> String {
    let join = |c: &Credit| format!("{}{}", c.name, c.joinphrase.as_deref().unwrap_or(""));
    credits.iter().map(join).collect()
}

/// Ordem de preferência entre lançamentos: oficial, álbum próprio, mais antigo.
fn rank(release: &Release) -> (bool, bool, u8, String) {
    let group = &release.release_group;
    let kind = match group.primary_type.as_deref() {
        Some("Album") => 0,
        Some("EP") => 1,
        Some("Single") => 2,
        _ => 3,
    };
    let date = release.date.clone().filter(|d| !d.is_empty());
    (
        release.status.as_deref() != Some("Official"),
        group.secondary_types.iter().any(|t| t != "Soundtrack"),
        kind,
        date.unwrap_or_else(|| "9999".into()),
    )
}

fn meta(recording: &Recording, release: Option<&Release>) -> Meta {
    let mut meta = Meta {
        title: recording.title.clone(),
        artist: credit(&recording.artist_credit),
        recording_id: recording.id.clone(),
        artist_id: recording.artist_credit.first().map(|c| c.artist.id.clone()).unwrap_or_default(),
        ..Default::default()
    };
    if let Some(release) = release {
        meta.album = release.title.clone();
        meta.album_artist = match credit(&release.artist_credit) {
            name if name.is_empty() => meta.artist.clone(),
            name => name,
        };
        meta.date = release.date.clone().unwrap_or_default();
        meta.release_id = release.id.clone();
        meta.group_id = release.release_group.id.clone();
        if let Some(medium) = release.media.first() {
            meta.disc = medium.position;
            meta.tracks = medium.track_count;
            meta.track = medium.track_offset.map(|before| before + 1);
        }
    }
    meta
}

/// As opções que conferem com o vídeo, da melhor para a pior.
fn choose(clues: &Clues, recordings: &[Recording], soundtrack: bool) -> Vec<Meta> {
    let mut found = Vec::new();
    for recording in recordings {
        // Durações parecidas empatam: quem decide é o lançamento, e só depois os segundos.
        let gap = clues.gap(recording).unwrap_or(CLIP_LENGTH);
        let far = gap > SAME_LENGTH;
        let gap = gap as u32;
        if soundtrack {
            let releases = recording.releases.iter();
            for release in releases.filter(|r| clues.same_soundtrack(recording, r)) {
                found.push(((far, rank(release), gap), meta(recording, Some(release))));
            }
        } else if clues.same_artist(recording) {
            for release in &recording.releases {
                found.push(((far, rank(release), gap), meta(recording, Some(release))));
            }
            if recording.releases.is_empty() {
                found.push(((true, rank(&Release::default()), gap), meta(recording, None)));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, meta)| meta).collect()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(AGENT)
        .build()
        .into()
}

/// Uma busca, esperando a vez e tentando de novo se o serviço estiver ocupado.
fn search(agent: &ureq::Agent, query: &str) -> Result<Vec<Recording>, String> {
    let (mut busy, mut offline) = (0, 0);
    loop {
        thread::sleep(PAUSE);
        let answer = agent
            .get(SEARCH)
            .query("query", query)
            .query("fmt", "json")
            .query("limit", "100")
            .call()
            .and_then(|mut r| r.body_mut().read_json::<Answer>());
        match answer {
            Ok(answer) => return Ok(answer.recordings),
            Err(ureq::Error::StatusCode(429 | 503)) if busy + 1 < BUSY_TRIES => busy += 1,
            Err(ureq::Error::StatusCode(code)) => return Err(format!("resposta {code}")),
            Err(_) if offline + 1 < OFFLINE_TRIES => offline += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// `campo:("a" OR "b")`
fn any_of<S: AsRef<str>>(field: &str, names: &[S]) -> String {
    let quote = |n: &S| format!("\"{}\"", n.as_ref().replace(['\\', '"'], " "));
    let names: Vec<String> = names.iter().map(quote).collect();
    format!("{field}:({})", names.join(" OR "))
}

fn cover(agent: &ureq::Agent, meta: &Meta) -> Option<Vec<u8>> {
    [("release", &meta.release_id), ("release-group", &meta.group_id)]
        .iter()
        .filter(|(_, id)| !id.is_empty())
        .find_map(|(kind, id)| {
            let url = format!("{COVERS}/{kind}/{id}/front-500");
            let data = agent.get(url).call().ok()?.body_mut().read_to_vec().ok()?;
            image::load_from_memory(&data).is_ok().then_some(data)
        })
}

/// Procura a música. `None` se nada confere com segurança; a capa pode faltar.
pub fn lookup(video: &Video) -> Result<Option<(Meta, Option<Vec<u8>>)>, String> {
    let clues = Clues::new(video);
    if clues.titles.is_empty() {
        return Ok(None);
    }
    let agent = agent();
    let titles = any_of("recording", &clues.titles);
    let by_artist = format!("{titles} AND {}", any_of("artist", &clues.artists));
    let mut queries = vec![(by_artist.clone(), false)];
    if let Some(seconds) = clues.duration {
        let (from, to) = ((seconds - SAME_LENGTH).max(0.0), seconds + SAME_LENGTH);
        let length = format!("dur:[{:.0} TO {:.0}]", from * 1000.0, to * 1000.0);
        queries.insert(0, (format!("{by_artist} AND {length}"), false));
        let works = clues.works();
        if !works.is_empty() {
            let works = any_of("release", &works);
            let query = format!("{titles} AND {works} AND secondarytype:soundtrack AND {length}");
            queries.push((query, true));
        }
    }
    for (query, soundtrack) in queries {
        let options = choose(&clues, &search(&agent, &query)?, soundtrack);
        let Some(best) = options.first() else {
            continue;
        };
        for option in options.iter().take(COVER_TRIES) {
            if let Some(data) = cover(&agent, option) {
                return Ok(Some((option.clone(), Some(data))));
            }
        }
        return Ok(Some((best.clone(), None)));
    }
    Ok(None)
}

/// Converte uma imagem qualquer em JPEG de tamanho razoável para a etiqueta.
pub fn to_jpeg(data: &[u8]) -> Option<Vec<u8>> {
    let mut image = image::load_from_memory(data).ok()?;
    if image.width().max(image.height()) > 1000 {
        image = image.thumbnail(1000, 1000);
    }
    let mut out = Cursor::new(Vec::new());
    image.to_rgb8().write_to(&mut out, ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

/// Grava as etiquetas com os mesmos campos que o Picard usa.
pub fn write(path: &Path, meta: &Meta, cover: Option<&[u8]>) -> id3::Result<()> {
    let mut tag = Tag::new();
    tag.set_title(&meta.title);
    for (id, value) in [("TPE1", &meta.artist), ("TALB", &meta.album), ("TPE2", &meta.album_artist)] {
        if !value.is_empty() {
            tag.set_text(id, value);
        }
    }
    if let Ok(date) = meta.date.parse() {
        tag.set_date_released(date);
        tag.set_date_recorded(date);
    }
    if let Some(track) = meta.track {
        tag.set_track(track);
        if let Some(total) = meta.tracks {
            tag.set_total_tracks(total);
        }
    }
    if let Some(disc) = meta.disc {
        tag.set_disc(disc);
    }
    if !meta.recording_id.is_empty() {
        tag.add_frame(UniqueFileIdentifier {
            owner_identifier: "http://musicbrainz.org".into(),
            identifier: meta.recording_id.clone().into_bytes(),
        });
    }
    for (name, value) in [
        ("MusicBrainz Artist Id", &meta.artist_id),
        ("MusicBrainz Album Id", &meta.release_id),
        ("MusicBrainz Release Group Id", &meta.group_id),
    ] {
        if !value.is_empty() {
            tag.add_frame(ExtendedText {
                description: name.into(),
                value: value.clone(),
            });
        }
    }
    if let Some(data) = cover {
        let format = image::guess_format(data).unwrap_or(ImageFormat::Jpeg);
        tag.add_frame(Picture {
            mime_type: format.to_mime_type().into(),
            picture_type: PictureType::CoverFront,
            description: String::new(),
            data: data.to_vec(),
        });
    }
    tag.write_to_path(path, Version::Id3v24)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(title: &str, channel: &str, duration: f64) -> Video {
        Video {
            title: title.into(),
            channel: Some(channel.into()),
            duration: Some(duration),
            ..Default::default()
        }
    }

    fn recording(title: &str, artist: &str, seconds: f64, note: &str) -> Recording {
        Recording {
            title: title.into(),
            length: Some(seconds * 1000.0),
            disambiguation: Some(note.into()),
            artist_credit: vec![Credit {
                name: artist.into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn finds_title_and_artist_in_common_video_titles() {
        let song = recording("Bohemian Rhapsody", "Queen", 355.0, "");
        for (title, channel) in [
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official"),
            ("Bohemian Rhapsody - Queen [HD]", "Alguém"),
            ("Bohemian Rhapsody (Remastered 2011)", "Queen - Topic"),
            ("Queen: Bohemian Rhapsody Official Video", "Alguém"),
            ("Bohemian Rhapsody", "QueenVEVO"),
        ] {
            assert!(Clues::new(&video(title, channel, 359.0)).same_artist(&song), "{title}");
        }
        let song = recording("アイドル", "YOASOBI", 212.0, "");
        let clip = video("YOASOBI「アイドル」 Official Music Video", "Ayase / YOASOBI", 226.0);
        assert!(Clues::new(&clip).same_artist(&song));
        let song = recording("(I Can’t Get No) Satisfaction", "The Rolling Stones", 224.0, "");
        let clip = video("The Rolling Stones - (I Can't Get No) Satisfaction (Lyrics)", "x", 226.0);
        assert!(Clues::new(&clip).same_artist(&song));
        let song = recording("Bad Romance", "Lady Gaga", 294.0, "");
        assert!(Clues::new(&video("Bad Romance", "LadyGagaVEVO", 308.0)).same_artist(&song));
    }

    #[test]
    fn refuses_other_songs_versions_and_artists() {
        let check = |title: &str, seconds, song: Recording| {
            Clues::new(&video(title, "Canal", seconds)).same_artist(&song)
        };
        let song = |note| recording("Bohemian Rhapsody", "Queen", 355.0, note);
        assert!(!check("Queen - Bohemian Rhapsody", 355.0, song("live, 1986")));
        assert!(!check("Queen - Bohemian Rhapsody (Live Aid)", 355.0, song("")));
        assert!(!check("Queen - Bohemian Rhapsody [1 HOUR]", 3600.0, song("")));
        assert!(!check("Queen - Bohemian Rhapsody", 900.0, song("")));
        assert!(!check("Queen - Radio Ga Ga", 355.0, song("")));
        assert!(!check("Bohemian Rhapsody", 355.0, song("")));
        assert!(!check("Panic - Bohemian Rhapsody", 355.0, song("")));
        // O nome da música não pode servir também de artista.
        assert!(!check("Queen", 200.0, recording("Queen", "Queen", 200.0, "")));
    }

    #[test]
    fn soundtrack_needs_the_work_and_the_length() {
        let mut release = Release {
            title: "Persona 5 Original Soundtrack".into(),
            ..Default::default()
        };
        release.release_group.secondary_types = vec!["Soundtrack".into()];
        let song = recording("Last Surprise", "目黒将司", 235.0, "");
        let check = |title: &str, seconds, release: &Release| {
            Clues::new(&video(title, "Canal", seconds)).same_soundtrack(&song, release)
        };
        assert!(check("Last Surprise - Persona 5 OST", 236.0, &release));
        assert!(!check("Last Surprise - Persona 5 OST", 300.0, &release));
        assert!(!check("Last Surprise - Persona 4 OST", 236.0, &release));
        release.release_group.secondary_types.push("Remix".into());
        assert!(!check("Last Surprise - Persona 5 OST", 236.0, &release));
    }

    #[test]
    fn prefers_the_oldest_official_album() {
        let release = |title: &str, kind: &str, extra: &[&str], date: &str| Release {
            title: title.into(),
            status: Some("Official".into()),
            date: Some(date.into()),
            release_group: Group {
                primary_type: Some(kind.into()),
                secondary_types: extra.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut song = recording("Bohemian Rhapsody", "Queen", 355.0, "");
        song.releases = vec![
            release("Coletânea", "Album", &["Compilation"], "1970"),
            release("Single", "Single", &[], "1975"),
            release("Relançamento", "Album", &[], "2011"),
            release("Original", "Album", &[], "1975-11-21"),
        ];
        let clues = Clues::new(&video("Queen - Bohemian Rhapsody", "x", 355.0));
        assert_eq!(choose(&clues, &[song], false)[0].album, "Original");
    }

    #[test]
    fn suggested_name_drops_only_the_noise() {
        let name = |title| suggestion(&video(title, "x", 1.0));
        assert_eq!(name("Fulano - Canção (Ao Vivo) [Official Video]"), "Fulano - Canção (Ao Vivo)");
    }

    #[test]
    fn chosen_images_become_reasonable_jpegs() {
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            let mut data = Cursor::new(Vec::new());
            image::RgbaImage::new(1600, 800).write_to(&mut data, format).unwrap();
            let jpeg = to_jpeg(&data.into_inner()).unwrap();
            assert_eq!(image::guess_format(&jpeg).unwrap(), ImageFormat::Jpeg);
            let image = image::load_from_memory(&jpeg).unwrap();
            assert_eq!((image.width(), image.height()), (1000, 500));
        }
        assert!(to_jpeg(b"nada").is_none());
    }

    /// Consulta de verdade: `cargo test --release busca_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn busca_real() {
        for (title, channel, seconds) in [
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official", 360.0),
            ("Monkeys Spinning Monkeys – Kevin MacLeod (No Copyright Music)", "Audio Library", 125.0),
            ("YOASOBI「アイドル」 Official Music Video", "Ayase / YOASOBI", 226.0),
            ("Last Surprise - Persona 5 OST", "Canal", 235.0),
            ("Heartache - Undertale OST", "Canal", 107.0),
            ("Meu vídeo caseiro das férias", "Canal", 100.0),
        ] {
            // CASO=Queen roda só os títulos com esse texto.
            if std::env::var("CASO").is_ok_and(|only| !title.contains(&only)) {
                continue;
            }
            match lookup(&video(title, channel, seconds)) {
                Ok(Some((m, c))) => println!("{title}\n  => {m:?}\n  capa: {:?}", c.map(|c| c.len())),
                other => println!("{title}\n  => {:?}", other.map(|_| "nada")),
            }
        }
    }
}
