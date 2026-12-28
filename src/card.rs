//! Desenha o cartão "tocando agora" no estilo do jogo.
//! As medidas são as do jogo em 1920x1080; `scale` ajusta para outras resoluções.

use std::{fs, path::Path};

use fontdue::{Font, FontSettings};
use id3::{Tag, TagLike, frame::PictureType};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap,
    PixmapPaint, Point, Rect, SpreadMode, Stroke, Transform,
};

use crate::{game_art, library};

pub const WIDTH: f32 = 592.0;
pub const HEIGHT: f32 = 84.0;
/// Espaço em volta do cartão para o brilho.
pub const PAD: f32 = 8.0;

/// O que vem dos metadados do MP3. Sem título ou capa, fica vazio ou cinza.
#[derive(Default)]
pub struct Info {
    pub title: String,
    pub cover: Option<Pixmap>,
}

pub fn read_info(path: &Path) -> Info {
    let Ok(tag) = Tag::read_from_path(path) else {
        return Info::default();
    };
    let cover = tag
        .pictures()
        .find(|p| p.picture_type == PictureType::CoverFront)
        .or_else(|| tag.pictures().next())
        .and_then(|p| decode(&p.data));
    Info {
        title: tag.title().unwrap_or_default().trim().to_owned(),
        cover,
    }
}

/// A capa como aparece no cartão: quadrada, cortada pelo centro.
pub fn square_cover(data: &[u8]) -> Option<image::RgbaImage> {
    Some(square(image::load_from_memory(data).ok()?))
}

fn decode(data: &[u8]) -> Option<Pixmap> {
    pixmap(&square_cover(data)?)
}

/// A capa de um pacote do jogo.
pub fn game_cover(path: &Path) -> Option<Pixmap> {
    pixmap(&square(game_art::cover(path)?.into()))
}

pub fn square(image: image::DynamicImage) -> image::RgbaImage {
    let filter = image::imageops::FilterType::Lanczos3;
    image.resize_to_fill(160, 160, filter).to_rgba8()
}

fn pixmap(image: &image::RgbaImage) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(160, 160)?;
    for (target, source) in pixmap.pixels_mut().iter_mut().zip(image.pixels()) {
        let [r, g, b, a] = source.0;
        *target = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(pixmap)
}

pub struct Fonts {
    title: Font,
    bold: Font,
    regular: Font,
}

impl Fonts {
    /// Para o título, um arquivo em `rocket-music/fontes/titulo.ttf` tem prioridade.
    pub fn load() -> Option<Self> {
        let load = |path: &Path| Font::from_bytes(fs::read(path).ok()?, FontSettings::default()).ok();
        let own = library::data_dir().join("fontes");
        let system = |p: &str| load(Path::new("/usr/share/fonts/truetype").join(p).as_path());
        let regular = system("liberation/LiberationSans-Regular.ttf")?;
        Some(Self {
            title: load(&own.join("titulo.ttf"))
                .or_else(|| load(&own.join("titulo.otf")))
                .or_else(|| system("ubuntu/Ubuntu[wdth,wght].ttf"))
                .unwrap_or_else(|| regular.clone()),
            bold: system("liberation/LiberationSansNarrow-Bold.ttf")
                .unwrap_or_else(|| regular.clone()),
            regular,
        })
    }
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn solid(color: Color) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color(color);
    paint
}

struct Canvas {
    pixmap: Pixmap,
    scale: f32,
}

impl Canvas {
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale).pre_translate(PAD, PAD)
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            let t = self.transform();
            self.pixmap.fill_rect(rect, paint, t, None);
        }
    }

    /// Contorno com brilho: traços cada vez mais largos e transparentes.
    fn glow(&mut self, x: f32, y: f32, w: f32, h: f32, [r, g, b]: [u8; 3]) {
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let path = PathBuilder::from_rect(rect);
        let t = self.transform();
        for (width, alpha) in [(10.0, 25), (7.0, 40), (4.5, 80), (2.0, 255)] {
            let stroke = Stroke {
                width,
                line_join: tiny_skia::LineJoin::Round,
                ..Default::default()
            };
            self.pixmap
                .stroke_path(&path, &solid(rgba(r, g, b, alpha)), &stroke, t, None);
        }
    }

    fn circle(&mut self, x: f32, y: f32, radius: f32, color: Color, outline: Option<f32>) {
        let Some(path) = PathBuilder::from_circle(x, y, radius) else {
            return;
        };
        let t = self.transform();
        match outline {
            Some(width) => {
                let stroke = Stroke {
                    width,
                    ..Default::default()
                };
                self.pixmap
                    .stroke_path(&path, &solid(color), &stroke, t, None);
            }
            None => self
                .pixmap
                .fill_path(&path, &solid(color), FillRule::Winding, t, None),
        }
    }

    fn text_width(&self, font: &Font, size: f32, text: &str) -> f32 {
        text.chars()
            .map(|c| font.metrics(c, size * self.scale).advance_width)
            .sum::<f32>()
            / self.scale
    }

    /// `x` é o começo do texto e `baseline` a linha de base.
    fn text(&mut self, font: &Font, size: f32, text: &str, x: f32, baseline: f32) {
        let mut pen = (x + PAD) * self.scale;
        let base = ((baseline + PAD) * self.scale).round() as i32;
        let (width, height) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        for c in text.chars() {
            let (m, coverage) = font.rasterize(c, size * self.scale);
            let left = pen.round() as i32 + m.xmin;
            let top = base - m.ymin - m.height as i32;
            for (i, &alpha) in coverage.iter().enumerate() {
                let px = left + (i % m.width) as i32;
                let py = top + (i / m.width) as i32;
                if alpha == 0 || px < 0 || py < 0 || px >= width || py >= height {
                    continue;
                }
                // Branco sobre o fundo, em alfa pré-multiplicado.
                let at = ((py * width + px) * 4) as usize;
                for channel in &mut self.pixmap.data_mut()[at..at + 4] {
                    let under = u32::from(*channel) * u32::from(255 - alpha) / 255;
                    *channel = (under + u32::from(alpha)) as u8;
                }
            }
            pen += m.advance_width;
        }
    }

    fn fit(&self, font: &Font, size: f32, text: &str, max: f32) -> String {
        if self.text_width(font, size, text) <= max {
            return text.to_owned();
        }
        let mut short: String = text.to_owned();
        while short.pop().is_some() {
            if self.text_width(font, size, &format!("{short}…")) <= max {
                break;
            }
        }
        format!("{short}…")
    }
}

pub fn render(info: &Info, fonts: &Fonts, scale: f32) -> Option<Pixmap> {
    let size = |v: f32| ((v + 2.0 * PAD) * scale).ceil() as u32;
    let mut c = Canvas {
        pixmap: Pixmap::new(size(WIDTH), size(HEIGHT))?,
        scale,
    };

    // Faixa escura com o azul sumindo para a direita.
    let stops = vec![
        GradientStop::new(0.0, rgba(7, 34, 62, 250)),
        GradientStop::new(0.55, rgba(1, 4, 10, 250)),
    ];
    let mut bar = solid(Color::BLACK);
    bar.shader = LinearGradient::new(
        Point::from_xy(85.0, 0.0),
        Point::from_xy(WIDTH, 0.0),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    c.glow(85.0, 5.0, WIDTH - 86.0, 74.0, [12, 78, 140]);
    c.fill(85.0, 5.0, WIDTH - 86.0, 74.0, &bar);

    // Capa (ou quadrado cinza) com moldura azul clara.
    c.glow(1.0, 1.0, 83.0, 82.0, [45, 165, 255]);
    c.fill(2.0, 2.0, 81.0, 80.0, &solid(rgba(4, 10, 20, 255)));
    match &info.cover {
        Some(cover) => {
            let side = 76.0 / cover.width() as f32;
            let paint = PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            };
            let t = c.transform().pre_translate(4.5, 4.0).pre_scale(side, side);
            c.pixmap
                .draw_pixmap(0, 0, cover.as_ref(), &paint, t, None);
        }
        None => c.fill(4.5, 4.0, 76.0, 76.0, &solid(rgba(112, 112, 112, 255))),
    }

    let title = c.fit(&fonts.title, 31.0, &info.title, 300.0);
    c.text(&fonts.title, 31.0, &title, 98.0, 41.0);

    // Selo "Tocando localmente" com um ícone verde de nota musical.
    let label = "Tocando localmente";
    let end = 125.0 + c.text_width(&fonts.bold, 21.0, label);
    let pill = solid(rgba(0, 0, 0, 215));
    c.fill(110.0, 50.0, end - 110.0, 25.0, &pill);
    c.circle(110.0, 62.5, 12.5, rgba(0, 0, 0, 215), None);
    c.circle(end, 62.5, 12.5, rgba(0, 0, 0, 215), None);
    c.circle(110.0, 62.5, 10.0, rgba(30, 215, 96, 255), None);
    let ink = solid(rgba(0, 0, 0, 255));
    c.circle(108.0, 66.0, 2.8, rgba(0, 0, 0, 255), None);
    c.fill(109.4, 56.5, 1.6, 9.5, &ink);
    c.fill(109.4, 56.5, 6.0, 2.6, &ink);
    c.text(&fonts.bold, 21.0, label, 125.0, 69.5);

    // "PULAR (RS)": o R3 pula a música.
    let skip = c.text_width(&fonts.regular, 17.0, "PULAR");
    c.text(&fonts.regular, 17.0, "PULAR", 552.0 - skip, 48.0);
    c.circle(567.0, 43.0, 9.0, Color::WHITE, Some(1.6));
    let rs = c.text_width(&fonts.bold, 11.0, "RS");
    c.text(&fonts.bold, 11.0, "RS", 567.0 - rs / 2.0, 47.0);
    // A ponta em cima do círculo indica o clique do analógico.
    let mut tip = PathBuilder::new();
    tip.move_to(562.0, 30.0);
    tip.line_to(572.0, 30.0);
    tip.line_to(567.0, 34.5);
    tip.close();
    let t = c.transform();
    c.pixmap
        .fill_path(&tip.finish()?, &solid(Color::WHITE), FillRule::Winding, t, None);

    Some(c.pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use id3::{Version, frame::Picture};

    #[test]
    fn missing_metadata_gives_empty_title_and_no_cover() {
        let info = read_info(Path::new("/nao/existe.mp3"));
        assert!(info.title.is_empty() && info.cover.is_none());
    }

    #[test]
    fn reads_title_and_cover_and_saves_a_preview() {
        let dir = std::env::temp_dir().join("rocket-music-card-test");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tagged.mp3");
        fs::write(&file, b"").unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([x as u8 * 4, y as u8 * 4, 90]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let mut tag = Tag::new();
        tag.set_title("DREAMING");
        tag.add_frame(Picture {
            mime_type: "image/png".into(),
            picture_type: PictureType::CoverFront,
            description: String::new(),
            data: png.into_inner(),
        });
        tag.write_to_path(&file, Version::Id3v24).unwrap();

        let info = read_info(&file);
        assert_eq!(info.title, "DREAMING");
        assert!(info.cover.is_some());

        let fonts = Fonts::load().unwrap();
        render(&info, &fonts, 1.0)
            .unwrap()
            .save_png(dir.join("cheio.png"))
            .unwrap();
        render(&Info::default(), &fonts, 1.0)
            .unwrap()
            .save_png(dir.join("vazio.png"))
            .unwrap();
    }
}
