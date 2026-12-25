//! Baixa o áudio de um vídeo com o yt-dlp, completa os dados e põe na lista.

use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
};

use crate::{
    engine::Cmd,
    library,
    metadata::{self, Meta, Video},
};

/// Um programa que falta e os comandos para instalar.
pub struct Missing {
    pub text: &'static str,
    pub commands: &'static [&'static str],
}

/// A música baixada que espera o usuário completar os dados.
pub struct Pending {
    audio: PathBuf,
    meta: Meta,
    pub reason: &'static str,
    pub name: String,
    /// Imagem do vídeo, como sugestão de capa.
    pub cover: Option<Vec<u8>>,
}

#[derive(Default)]
pub enum Stage {
    #[default]
    Idle,
    Working(&'static str, Option<f32>),
    Review(Pending),
    Done(String),
    Failed(String),
}

#[derive(Clone)]
pub struct Downloads {
    pub stage: Arc<Mutex<Stage>>,
    tx: Sender<Cmd>,
}

/// O programa no PATH ou onde o pipx instala, que só entra no PATH no próximo login.
fn program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(dirs::home_dir().map(|home| home.join(".local/bin")))
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

pub fn missing() -> Option<Missing> {
    if program("yt-dlp").is_none() {
        return Some(Missing {
            text: "O yt-dlp não está instalado. Para instalar, rode no terminal:",
            commands: &["sudo apt update", "sudo apt install pipx", "pipx install yt-dlp"],
        });
    }
    program("ffmpeg").is_none().then_some(Missing {
        text: "Falta o ffmpeg, que converte o áudio para MP3. Para instalar, rode no terminal:",
        commands: &["sudo apt update", "sudo apt install ffmpeg"],
    })
}

/// O endereço digitado, com o https:// que costuma faltar.
fn address(text: &str) -> Result<String, String> {
    let text = text.trim();
    let web = text.starts_with("https://") || text.starts_with("http://");
    if text.contains(char::is_whitespace) || !text.contains('.') || (!web && text.contains("://")) {
        return Err("Cole o link de um vídeo, como youtube.com/watch?v=...".into());
    }
    if text.contains("/playlist?") {
        return Err("Este link é de uma playlist. Cole o link de uma música só.".into());
    }
    Ok(if web { text.to_owned() } else { format!("https://{text}") })
}

/// Nome de arquivo aceito pelo sistema.
fn file_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| if c == '/' || c.is_control() { '-' } else { c })
        .collect();
    let mut name = name.trim().trim_start_matches('.').to_owned();
    // O limite é de 255 bytes, com a extensão e um possível " (2)".
    while name.len() > 200 {
        name.pop();
    }
    if name.is_empty() { "Música".into() } else { name }
}

/// Grava os dados e copia para a pasta do app. Devolve o caminho na lista.
fn finish(audio: &Path, meta: &Meta, cover: Option<&[u8]>) -> Result<PathBuf, String> {
    let fail = |e: String| format!("Não consegui salvar a música: {e}");
    metadata::write(audio, meta, cover).map_err(|e| fail(e.to_string()))?;
    let name = match meta.artist.as_str() {
        "" => meta.title.clone(),
        artist => format!("{artist} - {}", meta.title),
    };
    let named = audio.with_file_name(format!("{}.mp3", file_name(&name)));
    fs::rename(audio, &named).map_err(|e| fail(e.to_string()))?;
    let copy = library::import(&named, "musicas").map_err(|e| {
        // Volta ao nome de antes, para dar para salvar de novo.
        let _ = fs::rename(&named, audio);
        fail(e.to_string())
    })?;
    let _ = fs::remove_dir_all(folder());
    Ok(copy)
}

/// Pasta temporária do download em andamento.
fn folder() -> PathBuf {
    library::data_dir().join("baixando")
}

impl Downloads {
    pub fn new(tx: Sender<Cmd>) -> Self {
        Self {
            stage: Arc::default(),
            tx,
        }
    }

    fn set(&self, stage: Stage) {
        *self.stage.lock().unwrap() = stage;
    }

    pub fn start(&self, url: &str) {
        let url = match address(url) {
            Ok(url) => url,
            Err(e) => return self.set(Stage::Failed(e)),
        };
        self.set(Stage::Working("Abrindo o link…", None));
        let this = self.clone();
        thread::spawn(move || {
            let stage = this.run(&url).unwrap_or_else(Stage::Failed);
            this.set(stage);
        });
    }

    fn run(&self, url: &str) -> Result<Stage, String> {
        let folder = folder();
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).map_err(|e| format!("Não consegui criar a pasta: {e}"))?;
        let video = self.fetch(url, &folder)?;
        let audio = folder.join("audio.mp3");
        if !audio.is_file() {
            return Err("O yt-dlp não encontrou um áudio para baixar neste link.".into());
        }

        self.set(Stage::Working("Procurando os dados da música…", None));
        let (meta, reason) = match metadata::lookup(&video) {
            Ok(Some((meta, Some(cover)))) => {
                return self.add(&audio, &meta, Some(&cover)).map(Stage::Done);
            }
            Ok(Some((meta, None))) => (meta, "Encontrei a música, mas não a capa. Confira e salve:"),
            Ok(None) => (Meta::default(), "Não encontrei os dados desta música. Preencha e salve:"),
            Err(_) => (Meta::default(), "A busca de dados não respondeu. Preencha e salve:"),
        };
        let name = match meta.title.as_str() {
            "" => metadata::suggestion(&video),
            title => title.to_owned(),
        };
        Ok(Stage::Review(Pending {
            audio,
            meta,
            reason,
            name,
            cover: fs::read(folder.join("audio.jpg")).ok(),
        }))
    }

    /// Roda o yt-dlp, que deixa `audio.mp3` e `audio.jpg` na pasta.
    fn fetch(&self, url: &str, folder: &Path) -> Result<Video, String> {
        let program = program("yt-dlp").ok_or("O yt-dlp não está instalado.")?;
        let mut child = Command::new(program)
            .args(["--ignore-config", "--no-playlist", "--playlist-items", "1"])
            .args(["--match-filters", "!is_live", "--no-simulate", "--newline", "--progress"])
            .args(["--extract-audio", "--audio-format", "mp3", "--audio-quality", "0"])
            .args(["--write-thumbnail", "--convert-thumbnails", "jpg"])
            .args(["--print", "before_dl:DADOS %(.{title,track,artist,channel,duration})j"])
            .args(["--progress-template", "download:BAIXADO %(progress._percent_str)s"])
            .arg("--output")
            .arg(folder.join("audio.%(ext)s"))
            .args(["--", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Não consegui abrir o yt-dlp: {e}"))?;
        // Lido à parte, para o yt-dlp não travar com a saída de erro cheia.
        let mut stderr = child.stderr.take().unwrap();
        let errors = thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stderr.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });

        let mut video = Video::default();
        for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
            if let Some(data) = line.strip_prefix("DADOS ") {
                video = serde_json::from_str(data).unwrap_or_default();
            } else if let Some(percent) = line.strip_prefix("BAIXADO ") {
                let done = percent.trim().trim_end_matches('%').parse::<f32>();
                let done = done.ok().map(|p| p / 100.0);
                self.set(match done {
                    Some(p) if p >= 1.0 => Stage::Working("Convertendo para MP3…", None),
                    done => Stage::Working("Baixando…", done),
                });
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let errors = errors.join().unwrap_or_default();
        if status.success() {
            return Ok(video);
        }
        let reason = errors.lines().rev().find_map(|l| l.strip_prefix("ERROR: "));
        Err(format!("O yt-dlp não conseguiu baixar: {}", reason.unwrap_or("erro desconhecido")))
    }

    fn add(&self, audio: &Path, meta: &Meta, cover: Option<&[u8]>) -> Result<String, String> {
        let song = finish(audio, meta, cover)?;
        let title = library::title(&song);
        let _ = self.tx.send(Cmd::Added(song));
        Ok(title)
    }

    /// Botão SALVAR: usa o nome e a imagem escolhidos.
    pub fn save(&self, pending: &Pending, name: &str, cover: Option<&[u8]>) -> Result<(), String> {
        let mut meta = pending.meta.clone();
        meta.title = match name.trim() {
            "" => pending.name.clone(),
            name => name.to_owned(),
        };
        let title = self.add(&pending.audio, &meta, cover)?;
        self.set(Stage::Done(title));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_links_and_refuses_the_rest() {
        assert_eq!(address(" youtu.be/abc ").unwrap(), "https://youtu.be/abc");
        assert_eq!(address("http://a.com/b").unwrap(), "http://a.com/b");
        for bad in ["", "queen", "nome da música.", "file:///etc/x.mp3"] {
            assert!(address(bad).is_err(), "{bad}");
        }
        assert!(address("https://www.youtube.com/playlist?list=PL1").is_err());
        // Um vídeo aberto a partir de uma playlist vale: só ele é baixado.
        assert!(address("https://www.youtube.com/watch?v=a&list=PL1").is_ok());
    }

    #[test]
    fn file_names_are_always_valid() {
        assert_eq!(file_name("AC/DC - T.N.T."), "AC-DC - T.N.T.");
        assert_eq!(file_name(" ../x"), "-x");
        assert_eq!(file_name("..."), "Música");
        assert!(file_name(&"母".repeat(300)).len() <= 200);
    }

    /// Baixa de verdade, numa pasta de teste:
    /// `XDG_DATA_HOME=... LINK=... cargo test --release baixa_de_verdade -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn baixa_de_verdade() {
        let (tx, rx) = std::sync::mpsc::channel();
        let downloads = Downloads::new(tx);
        match downloads.run(&std::env::var("LINK").unwrap()).unwrap() {
            Stage::Done(title) => println!("na lista: {title}"),
            Stage::Review(pending) => {
                println!("{} {:?}", pending.reason, pending.name);
                let cover = pending.cover.clone();
                downloads.save(&pending, "Nome escolhido", cover.as_deref()).unwrap();
            }
            _ => unreachable!(),
        }
        let Ok(Cmd::Added(song)) = rx.try_recv() else {
            panic!("não foi para a lista");
        };
        let info = crate::card::read_info(&song);
        println!("{song:?}: {:?}, capa: {}", info.title, info.cover.is_some());
        assert!(!info.title.is_empty() && info.cover.is_some() && !folder().exists());
    }
}
