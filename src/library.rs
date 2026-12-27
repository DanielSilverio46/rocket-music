//! Lista de músicas e preferências, salvas em ~/.local/share/rocket-music.

use std::{collections::HashMap, fs, fs::File, io, path::Path, path::PathBuf};

use rodio::{Decoder, Source};
use serde::{Deserialize, Serialize};

use crate::{loudness::Loudness, shuffle::History, wem::Wem};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Library {
    pub songs: Vec<PathBuf>,
    /// Músicas da lista marcadas para tocar no gol.
    pub goal_songs: Vec<PathBuf>,
    /// Formato antigo (arquivo separado), convertido ao carregar.
    #[serde(skip_serializing)]
    goal_song: Option<PathBuf>,
    pub player_name: String,
    pub shuffle: bool,
    /// O que já tocou, para a ordem aleatória não repetir cedo.
    pub history: History,
    pub volume: f32,
    /// Igualar o volume das músicas.
    pub normalize: bool,
    /// Tocar também as músicas do Rocket League.
    pub game_songs: bool,
    /// Volume medido de cada música.
    pub loudness: HashMap<PathBuf, Loudness>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            songs: Vec::new(),
            goal_songs: Vec::new(),
            goal_song: None,
            player_name: String::new(),
            shuffle: true,
            history: History::default(),
            volume: 0.7,
            normalize: true,
            game_songs: true,
            loudness: HashMap::new(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("rocket-music")
}

pub fn title(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Abre uma música para tocar ou medir: MP3 ou as do jogo.
pub fn open(path: &Path) -> Result<Box<dyn Source + Send>, String> {
    if path.extension().is_some_and(|e| e == "wem") {
        return Ok(Box::new(Wem::open(path)?));
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    Ok(Box::new(Decoder::try_from(file).map_err(|e| e.to_string())?))
}

pub fn is_mp3(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
}

impl Library {
    pub fn load() -> Self {
        let file = data_dir().join("library.json");
        let Ok(text) = fs::read_to_string(&file) else {
            return Self::default();
        };
        let mut library: Self = serde_json::from_str(&text).unwrap_or_else(|_| {
            // Não perder a lista antiga caso o arquivo esteja corrompido.
            let _ = fs::copy(&file, file.with_extension("json.corrompido"));
            Self::default()
        });
        library.migrate();
        library
    }

    /// A música de gol antiga entra na lista, já marcada.
    fn migrate(&mut self) {
        if let Some(path) = self.goal_song.take() {
            if !self.songs.contains(&path) {
                self.songs.push(path.clone());
            }
            if !self.goal_songs.contains(&path) {
                self.goal_songs.push(path);
            }
        }
    }

    pub fn toggle_goal(&mut self, path: PathBuf) {
        match self.goal_songs.iter().position(|p| *p == path) {
            Some(i) => {
                self.goal_songs.remove(i);
            }
            None => self.goal_songs.push(path),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let dir = data_dir();
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("library.json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, dir.join("library.json"))
    }
}

/// Copia o MP3 para a pasta do app, para a lista não quebrar se o original for movido.
pub fn import(source: &Path, folder: &str) -> io::Result<PathBuf> {
    let dir = data_dir().join(folder);
    fs::create_dir_all(&dir)?;
    let stem = title(source);
    let mut target = dir.join(format!("{stem}.mp3"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{stem} ({n}).mp3"));
        n += 1;
    }
    fs::copy(source, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_goal_song_joins_the_list_already_selected() {
        let mut library: Library =
            serde_json::from_str(r#"{"songs":["a.mp3"],"goal_song":"g.mp3"}"#).unwrap();
        library.migrate();
        assert_eq!(library.songs, [PathBuf::from("a.mp3"), "g.mp3".into()]);
        assert_eq!(library.goal_songs, [PathBuf::from("g.mp3")]);
        library.toggle_goal("g.mp3".into());
        assert!(library.goal_songs.is_empty());
    }
}
