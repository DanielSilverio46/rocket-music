//! Reconhece o menu principal pela imagem do jogo: nem a Stats API nem o
//! registro do jogo avisam em qual menu o jogador está.
//!
//! `assets/menu.png` tem os textos GARAGEM, CLUBE, PERFIL, CONFIGURAÇÕES e
//! SAIR, recortados de uma tela em 1920x1080 (jogo em português).

use image::GrayImage;

const ROW_WIDTH: u32 = 180;
const ROW_HEIGHT: u32 = 24;
/// Posição de cada linha na tela em 1920x1080.
const LEFT: f32 = 56.0;
const TOPS: [f32; 5] = [589.0, 642.0, 695.0, 747.0, 800.0];

/// Pedaço da janela a capturar (x, y, largura, altura).
pub fn region(window_width: u16) -> (i16, i16, u16, u16) {
    let scale = f32::from(window_width) / 1920.0;
    let height = TOPS[4] + ROW_HEIGHT as f32 - TOPS[0];
    (
        (LEFT * scale).round() as i16,
        (TOPS[0] * scale).round() as i16,
        (ROW_WIDTH as f32 * scale).round() as u16,
        (height * scale).round() as u16,
    )
}

pub struct Menu {
    template: GrayImage,
}

impl Menu {
    pub fn load() -> Option<Self> {
        let template = image::load_from_memory(include_bytes!("../assets/menu.png")).ok()?;
        Some(Self {
            template: template.to_luma8(),
        })
    }

    /// `bgrx` é a captura de `region()`, 4 bytes por ponto.
    pub fn matches(&self, bgrx: &[u8], width: u16, height: u16) -> bool {
        let (width, height) = (usize::from(width), usize::from(height));
        if width == 0 || height == 0 || bgrx.len() < width * height * 4 {
            return false;
        }
        let scale = width as f32 / ROW_WIDTH as f32;
        let luma = |x: f32, y: f32| {
            let x = ((x * scale) as usize).min(width - 1);
            let y = ((y * scale) as usize).min(height - 1);
            let p = &bgrx[(y * width + x) * 4..];
            (u32::from(p[2]) * 30 + u32::from(p[1]) * 59 + u32::from(p[0]) * 11) / 100
        };
        let rows = TOPS.iter().enumerate().filter(|(row, top)| {
            // Letras (claras) e fundo da barra (escuro) contados separadamente.
            let (mut text, mut text_ok, mut back, mut back_ok) = (0, 0, 0, 0);
            for y in 0..ROW_HEIGHT {
                for x in 0..ROW_WIDTH {
                    let expected = self.template.get_pixel(x, *row as u32 * ROW_HEIGHT + y)[0];
                    let seen = luma(x as f32 + 0.5, *top - TOPS[0] + y as f32 + 0.5);
                    if expected > 170 {
                        text += 1;
                        text_ok += u32::from(seen > 130);
                    } else if expected < 60 {
                        back += 1;
                        back_ok += u32::from(seen < 90);
                    }
                }
            }
            text_ok * 100 >= text * 70 && back_ok * 100 >= back * 90
        });
        // Duas linhas podem estar diferentes, por exemplo a selecionada.
        rows.count() >= 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monta a captura a partir de uma tela inteira reduzida ou ampliada.
    fn capture(screen: &image::DynamicImage, width: u32) -> (Vec<u8>, u16, u16) {
        let screen = screen.resize_exact(
            width,
            width * 9 / 16,
            image::imageops::FilterType::Triangle,
        );
        let (x, y, w, h) = region(width as u16);
        let data = screen
            .crop_imm(x as u32, y as u32, w.into(), h.into())
            .to_rgba8()
            .pixels()
            .flat_map(|p| [p[2], p[1], p[0], 0])
            .collect();
        (data, w, h)
    }

    #[test]
    fn rejects_blank_and_flat_screens() {
        let menu = Menu::load().unwrap();
        let (_, _, w, h) = region(1920);
        for level in [0u8, 128, 255] {
            let data = vec![level; usize::from(w) * usize::from(h) * 4];
            assert!(!menu.matches(&data, w, h));
        }
    }

    /// `MENU_TELAS=a.png,b.png cargo test telas -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn telas() {
        let menu = Menu::load().unwrap();
        for path in std::env::var("MENU_TELAS").unwrap().split(',') {
            let screen = image::open(path).unwrap();
            for width in [1920, 1600, 1280] {
                let (data, w, h) = capture(&screen, width);
                println!("{path} {width}: {}", menu.matches(&data, w, h));
            }
        }
    }
}
