//! Título, artista, álbum e capa das músicas da lista, lidos dos MP3 em segundo plano.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
};

use eframe::egui::{Color32, ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};
use id3::{Tag, TagLike, frame::PictureType};

use crate::{albums, card, library};

/// A capa aparece em vários tamanhos; os mipmaps evitam serrilhado nos menores.
pub const COVER: TextureOptions =
    TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));

pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: albums::Tagged,
    pub cover: Option<TextureHandle>,
}

impl Track {
    /// Só o nome do arquivo, enquanto os dados não chegam ou quando não existem.
    fn unnamed(path: &Path) -> Self {
        Self {
            title: library::title(path),
            artist: String::new(),
            album: albums::Tagged::default(),
            cover: None,
        }
    }

    fn read(ctx: &Context, path: &Path) -> Self {
        let mut track = Self::unnamed(path);
        let Ok(tag) = Tag::read_from_path(path) else {
            return track;
        };
        if let Some(title) = tag.title().map(str::trim).filter(|t| !t.is_empty()) {
            track.title = title.to_owned();
        }
        track.artist = tag.artist().unwrap_or_default().trim().to_owned();
        track.album.name = tag.album().unwrap_or_default().trim().to_owned();
        let group = tag.extended_texts().find(|t| t.description == "MusicBrainz Release Group Id");
        track.album.group = group.map(|t| t.value.clone()).unwrap_or_default();
        let cover = tag
            .pictures()
            .find(|p| p.picture_type == PictureType::CoverFront)
            .or_else(|| tag.pictures().next())
            .and_then(|p| card::square_cover(&p.data));
        track.cover = cover.map(|image| {
            let size = [image.width() as usize, image.height() as usize];
            let pixels = image.pixels().map(|p| {
                let [r, g, b, a] = p.0;
                Color32::from_rgba_unmultiplied(r, g, b, a)
            });
            let image = ColorImage::new(size, pixels.collect());
            ctx.load_texture(path.to_string_lossy(), image, COVER)
        });
        track
    }
}

pub struct Tracks {
    loaded: Arc<Mutex<HashMap<PathBuf, Arc<Track>>>>,
    asked: HashSet<PathBuf>,
    ask: Sender<PathBuf>,
}

impl Tracks {
    pub fn new(ctx: &Context) -> Self {
        let (ask, asked) = mpsc::channel::<PathBuf>();
        let loaded = Arc::new(Mutex::new(HashMap::new()));
        let (ctx, target) = (ctx.clone(), loaded.clone());
        thread::spawn(move || {
            for path in asked {
                let track = Arc::new(Track::read(&ctx, &path));
                target.lock().unwrap().insert(path, track);
                ctx.request_repaint();
            }
        });
        Self {
            loaded,
            asked: HashSet::new(),
            ask,
        }
    }

    pub fn get(&mut self, path: &Path) -> Arc<Track> {
        if let Some(track) = self.loaded.lock().unwrap().get(path) {
            return track.clone();
        }
        if self.asked.insert(path.to_owned()) {
            let _ = self.ask.send(path.to_owned());
        }
        Arc::new(Track::unnamed(path))
    }

    /// Esquece o que saiu da lista: outra música pode voltar com o mesmo arquivo.
    pub fn keep(&mut self, songs: &[PathBuf]) {
        if self.asked.iter().all(|path| songs.contains(path)) {
            return;
        }
        self.asked.retain(|path| songs.contains(path));
        self.loaded.lock().unwrap().retain(|path, _| songs.contains(path));
    }
}
