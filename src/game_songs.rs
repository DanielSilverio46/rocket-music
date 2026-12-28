//! Músicas do próprio Rocket League, lidas da pasta do jogo sem copiar nada.

use std::{collections::HashMap, fs, path::Path, path::PathBuf, time::Duration};

use crate::{
    game,
    game_art::{Art, Catalog},
    wem::Header,
};

/// Mais curto que isto são efeitos, vinhetas e trechos de gol.
const SHORTEST: Duration = Duration::from_secs(100);

#[derive(Clone, Debug, PartialEq)]
pub struct GameSong {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub art: Art,
}

/// As músicas da primeira instalação que tiver alguma, por artista e título.
pub fn find() -> Vec<GameSong> {
    game::install_dirs()
        .iter()
        .map(|dir| scan(&dir.join("TAGame/CookedPCConsole")))
        .find(|songs| !songs.is_empty())
        .unwrap_or_default()
}

fn scan(dir: &Path) -> Vec<GameSong> {
    let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    // Os `.ewem` são criptografados e ficam de fora.
    let songs = files.filter(|p| p.extension().is_some_and(|e| e == "wem"));
    let catalog = Catalog::read(dir);
    let found = songs.filter_map(|path| {
        let header = Header::read(&path).ok()?;
        (header.length >= SHORTEST && !header.label.is_empty())
            .then_some((path, header.label, header.length))
    });
    choose(found, &catalog)
}

/// O jogo repete músicas e guarda versões cortadas: fica uma de cada, a mais inteira.
fn choose(
    found: impl Iterator<Item = (PathBuf, String, Duration)>,
    catalog: &Catalog,
) -> Vec<GameSong> {
    let mut best: HashMap<String, ((bool, Duration, PathBuf), GameSong)> = HashMap::new();
    for (path, label, length) in found {
        let (artist, title) = names(&label);
        let whole = !label.to_lowercase().contains("_rled");
        let rank = (whole, length, path.clone());
        let art = catalog.art(&label);
        let song = GameSong { path, title, artist, art };
        let key = format!("{}\n{}", song.artist, song.title).replace(' ', "").to_lowercase();
        if best.get(&key).is_none_or(|(other, _)| rank > *other) {
            best.insert(key, (rank, song));
        }
    }
    let mut songs: Vec<GameSong> = best.into_values().map(|(_, song)| song).collect();
    // As sem artista vão para o fim.
    songs.sort_by_cached_key(|s| {
        (s.artist.is_empty(), s.artist.to_lowercase(), s.title.to_lowercase(), s.path.clone())
    });
    songs
}

/// "DionTimmer_InternetBoy_featMicahMartin_RLedit" vira
/// ("Dion Timmer", "Internet Boy feat. Micah Martin").
fn names(label: &str) -> (String, String) {
    if !label.contains('_')
        && let Some((artist, title)) = label.split_once(" - ")
    {
        return (artist.trim().to_owned(), title.trim().to_owned());
    }
    let mut parts: Vec<&str> = label.split('_').map(str::trim).filter(|p| !p.is_empty()).collect();
    let number = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    // Marcas de versão no fim e número de faixa no começo.
    while parts.len() > 1
        && parts.last().is_some_and(|p| {
            let p = p.to_lowercase();
            p.starts_with("rled") || p == "finalmix" || p == "48khz24bit"
        })
    {
        parts.pop();
    }
    if parts.len() > 1 && (number(parts[0]) || parts[0] == "Anthem") {
        parts.remove(0);
    }
    let words = parts.iter().map(|part| {
        let guest = part.strip_prefix("feat").or_else(|| part.strip_prefix("Feat"));
        match guest.filter(|g| g.starts_with(|c: char| !c.is_lowercase())) {
            Some(guest) => format!("feat. {}", spaced(guest)),
            None => spaced(part),
        }
    });
    let words: Vec<String> = words.collect();
    match &words[..] {
        [] => (String::new(), label.to_owned()),
        // "Stainless_01": só o número não serve de título.
        [artist, rest @ ..] if !rest.is_empty() && !rest.iter().all(|w| number(w)) => {
            (artist.clone(), rest.join(" "))
        }
        all => (String::new(), all.join(" ")),
    }
}

/// Separa as palavras: "WhatIsLove" vira "What Is Love".
pub(crate) fn spaced(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let before = chars[i - 1];
            let word = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let scottish = i >= 2 && chars[i - 2..i] == ['M', 'c'];
            if (before.is_lowercase() && !scottish) || (before.is_alphanumeric() && !before.is_lowercase() && word) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wem::Wem;
    use rodio::Source;

    #[test]
    fn labels_become_artist_and_title() {
        for (label, artist, title) in [
            ("Vicetone_Apex", "Vicetone", "Apex"),
            ("Haddaway_WhatIsLove", "Haddaway", "What Is Love"),
            ("BritneySpears_OopsIDidItAgain", "Britney Spears", "Oops I Did It Again"),
            ("AL3JANDRO_SoGood_RLedit", "AL3JANDRO", "So Good"),
            ("DionTimmer_InternetBoy_featMicahMartin_RLedit", "Dion Timmer", "Internet Boy feat. Micah Martin"),
            ("Grant_Wishes_featMcCall", "Grant", "Wishes feat. McCall"),
            ("2ts_Anthem_01_FinalMix", "2ts", "Anthem 01"),
            ("02_AngelWings", "", "Angel Wings"),
            ("Stainless_01", "", "Stainless 01"),
            ("Anthem_Dragoncat_04", "", "Dragoncat 04"),
            ("Internet Girl - TREAT HIM (CLEAN)", "Internet Girl", "TREAT HIM (CLEAN)"),
        ] {
            assert_eq!(names(label), (artist.to_owned(), title.to_owned()), "{label}");
        }
    }

    #[test]
    fn keeps_one_copy_and_prefers_the_whole_song() {
        let song = |path: &str, label: &str, secs| {
            (PathBuf::from(path), label.to_owned(), Duration::from_secs(secs))
        };
        let songs = choose(
            [
                song("1", "Zed_Fim", 150),
                song("2", "Ana_Sol_RLedit", 300),
                song("3", "Ana_Sol", 200),
                song("4", "ANA_SOL", 190),
                song("6", "BiaLua_ForMe", 180),
                song("7", "Bialua_Forme", 170),
                song("5", "07_Lacuna", 200),
            ]
            .into_iter(),
            &Catalog::default(),
        );
        let paths: Vec<_> = songs.iter().map(|s| s.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["3", "6", "1", "5"]);
    }

    /// Lista e decodifica as músicas do jogo instalado:
    /// `cargo test --release musicas_do_jogo -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn musicas_do_jogo() {
        let start = std::time::Instant::now();
        let songs = find();
        println!("{} músicas em {:?}", songs.len(), start.elapsed());
        std::thread::scope(|scope| {
            for part in songs.chunks(songs.len().div_ceil(4).max(1)) {
                scope.spawn(move || {
                    for song in part {
                        let mut wem = Wem::open(&song.path).unwrap();
                        let rate = f64::from(wem.sample_rate().get()) * f64::from(wem.channels().get());
                        let length = wem.total_duration().unwrap().as_secs_f64();
                        let (count, loudest) =
                            wem.by_ref().fold((0u64, 0f32), |(n, top), s| (n + 1, top.max(s.abs())));
                        assert!((count as f64 / rate - length).abs() < 0.001, "{song:?}");
                        assert!(loudest > 0.05 && loudest < 4.0, "{song:?} {loudest}");
                    }
                });
            }
        });
        for song in &songs {
            let cover = song.art.cover.is_some() || song.art.album_cover.is_some();
            println!("{} | {} | {} | capa: {cover}", song.artist, song.title, song.art.album);
        }
    }
}
