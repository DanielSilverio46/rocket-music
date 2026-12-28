//! Reconhece o menu principal e o de pausa pela imagem do jogo: nem a Stats API
//! nem o registro do jogo avisam em qual menu o jogador está.
//!
//! O que se procura é o formato dos menus, e não as palavras, para funcionar em
//! qualquer idioma: as placas escuras do menu principal e os botões azuis da
//! pausa, com a posição, o espaçamento e as cores que o jogo usa. As medidas
//! são de telas em 1920x1080.

/// Placas do menu principal, da GARAGEM até SAIR. As de cima ficam de fora,
/// porque a loja tem outra cor e os eventos acrescentam linhas.
const PLATES: usize = 5;
/// Meio da fresta acima da primeira placa, e distância entre as frestas.
const PLATES_TOP: f32 = 574.5;
const PLATE_PITCH: f32 = 52.7;
/// Da margem antes do texto até antes do losango de novidade.
const PLATE_LEFT: f32 = 42.0;
const PLATE_RIGHT: f32 = 320.0;
/// O texto começa neste trecho em todas as placas.
const TEXT_LEFT: f32 = 52.0;
const TEXT_START: f32 = 72.0;

/// Botões da pausa: a altura muda conforme a quantidade de botões do modo,
/// então procuramos numa faixa no meio da tela.
const PAUSE_LEFT: f32 = 786.0;
const PAUSE_RIGHT: f32 = 1134.0;
const PAUSE_TOP: f32 = 300.0;
const PAUSE_BOTTOM: f32 = 870.0;
const BUTTON_PITCH: f32 = 49.67;
/// Parte de cima do botão, de cor lisa, e onde ele termina com uma borda.
const BUTTON_FLAT: f32 = 20.0;
const BUTTON_END: [f32; 2] = [36.0, 49.0];
const BUTTON: [u8; 3] = [27, 73, 107];
/// O botão aceso: branco-gelo, ou laranja como nas partidas online.
const BUTTON_LIT: [[u8; 3]; 2] = [[195, 240, 255], [245, 115, 2]];
const MIN_BUTTONS: usize = 3;

/// Pedaço da janela a capturar (x, y, largura, altura).
type Region = (i16, i16, u16, u16);

fn scaled(window_width: u16, left: f32, top: f32, right: f32, bottom: f32) -> Region {
    let scale = f32::from(window_width) / 1920.0;
    (
        (left * scale).round() as i16,
        (top * scale).round() as i16,
        ((right - left) * scale).round() as u16,
        ((bottom - top) * scale).round() as u16,
    )
}

/// O que capturar na partida.
pub fn pause_region(window_width: u16) -> Region {
    scaled(
        window_width,
        PAUSE_LEFT,
        PAUSE_TOP,
        PAUSE_RIGHT,
        PAUSE_BOTTOM,
    )
}

/// O que capturar fora da partida.
pub fn region(window_width: u16) -> Region {
    let bottom = PLATES_TOP + PLATE_PITCH * PLATES as f32;
    scaled(window_width, PLATE_LEFT, PLATES_TOP, PLATE_RIGHT, bottom)
}

/// Uma captura BGRX (4 bytes por ponto), lida em coordenadas de 1920x1080.
struct Capture<'a> {
    bgrx: &'a [u8],
    width: usize,
    height: usize,
    left: f32,
    top: f32,
    scale: f32,
}

impl<'a> Capture<'a> {
    fn new(bgrx: &'a [u8], size: (u16, u16), left: f32, top: f32, right: f32) -> Option<Self> {
        let (width, height) = (usize::from(size.0), usize::from(size.1));
        (width > 0 && height > 0 && bgrx.len() >= width * height * 4).then(|| Self {
            bgrx,
            width,
            height,
            left,
            top,
            scale: width as f32 / (right - left),
        })
    }

    fn rgb(&self, x: f32, y: f32) -> [u8; 3] {
        let x = (((x - self.left) * self.scale) as usize).min(self.width - 1);
        let y = (((y - self.top) * self.scale) as usize).min(self.height - 1);
        let at = (y * self.width + x) * 4;
        [self.bgrx[at + 2], self.bgrx[at + 1], self.bgrx[at]]
    }

    fn luma(&self, x: f32, y: f32) -> u32 {
        let [r, g, b] = self.rgb(x, y).map(u32::from);
        (r * 30 + g * 59 + b * 11) / 100
    }
}

/// Os pontos de `from` até `to`, de `step` em `step`.
fn steps(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> + Clone {
    (0..((to - from) / step) as usize).map(move |i| from + (i as f32 + 0.5) * step)
}

/// O menu principal está na captura de `region()`?
pub fn is_main(bgrx: &[u8], width: u16, height: u16) -> bool {
    let Some(seen) = Capture::new(bgrx, (width, height), PLATE_LEFT, PLATES_TOP, PLATE_RIGHT)
    else {
        return false;
    };
    let plates = (0..PLATES).filter(|&i| is_plate(&seen, PLATES_TOP + PLATE_PITCH * i as f32));
    // Uma pode estar diferente: a selecionada fica clara.
    plates.count() >= PLATES - 1
}

/// Uma placa escura, com texto claro no meio que começa na margem.
fn is_plate(seen: &Capture, top: f32) -> bool {
    // Acima e abaixo do texto só existe a placa.
    let edges = [top + 6.0, top + 9.0, top + 44.0, top + 47.0];
    let clear = |y: f32| steps(TEXT_LEFT, PLATE_RIGHT, 3.0).map(move |x| (x, y));
    let (mut dark, mut all) = (0, 0);
    for (x, y) in edges.into_iter().flat_map(clear) {
        all += 1;
        dark += u32::from(seen.luma(x, y) < 60);
    }
    if dark * 100 < all * 95 {
        return false;
    }
    let is_text = |x: f32| steps(top + 12.0, top + 41.0, 1.0).any(|y| seen.luma(x, y) > 130);
    let margin = steps(PLATE_LEFT, TEXT_LEFT, 1.0).any(is_text);
    let start = steps(TEXT_LEFT, TEXT_START, 1.0).any(is_text);
    !margin && start
}

/// O menu de pausa está na captura de `pause_region()`?
pub fn is_paused(bgrx: &[u8], width: u16, height: u16) -> bool {
    let Some(seen) = Capture::new(bgrx, (width, height), PAUSE_LEFT, PAUSE_TOP, PAUSE_RIGHT) else {
        return false;
    };
    let last = PAUSE_BOTTOM - BUTTON_PITCH * MIN_BUTTONS as f32;
    steps(PAUSE_TOP, last, 1.0).any(|top| {
        let mut selected = 0;
        (0..MIN_BUTTONS).all(|i| {
            let top = top + BUTTON_PITCH * i as f32;
            is_button(&seen, top, BUTTON) || {
                selected += 1;
                selected == 1 && BUTTON_LIT.iter().any(|&lit| is_button(&seen, top, lit))
            }
        })
    })
}

/// Um botão da pausa: a mesma cor lisa nas duas pontas, que acaba embaixo.
fn is_button(seen: &Capture, top: f32, color: [u8; 3]) -> bool {
    let is_color = |x: f32, y: f32| {
        let rgb = seen.rgb(x, y);
        rgb.iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 6)
    };
    [PAUSE_LEFT + 6.0, PAUSE_RIGHT - 6.0].into_iter().all(|x| {
        steps(top + 3.0, top + BUTTON_FLAT, 2.0).all(|y| is_color(x, y))
            && steps(top + BUTTON_END[0], top + BUTTON_END[1], 1.0).any(|y| !is_color(x, y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monta a captura a partir de uma tela inteira reduzida ou ampliada.
    fn capture(
        screen: &image::DynamicImage,
        width: u32,
        region: fn(u16) -> Region,
    ) -> (Vec<u8>, u16, u16) {
        let screen =
            screen.resize_exact(width, width * 9 / 16, image::imageops::FilterType::Triangle);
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
        let (_, _, w, h) = region(1920);
        for level in [0u8, 128, 255] {
            let data = vec![level; usize::from(w) * usize::from(h) * 4];
            assert!(!is_main(&data, w, h));
            let (_, _, w, h) = pause_region(1920);
            let data = vec![level; usize::from(w) * usize::from(h) * 4];
            assert!(!is_paused(&data, w, h));
        }
    }

    /// Uma tela de 1920x1080 com fundo de cor única.
    fn screen(back: [u8; 3]) -> image::RgbImage {
        image::RgbImage::from_pixel(1920, 1080, image::Rgb(back))
    }

    fn fill(screen: &mut image::RgbImage, x: [f32; 2], y: [f32; 2], color: [u8; 3]) {
        for y in y[0] as u32..y[1] as u32 {
            for x in x[0] as u32..x[1] as u32 {
                screen.put_pixel(x, y, image::Rgb(color));
            }
        }
    }

    /// Riscos no lugar das letras: o reconhecimento não pode depender delas.
    fn letters(screen: &mut image::RgbImage, x: [f32; 2], y: [f32; 2], color: [u8; 3]) {
        for x in steps(x[0], x[1], 9.0) {
            fill(screen, [x - 4.0, x], y, color);
        }
    }

    fn main_menu(back: [u8; 3], selected: Option<usize>, text: f32) -> image::RgbImage {
        let mut screen = screen(back);
        for i in 0..PLATES {
            let top = PLATES_TOP + PLATE_PITCH * i as f32;
            let light = selected == Some(i);
            let (plate, ink) = if light {
                ([190, 235, 250], [0, 90, 150])
            } else {
                ([20; 3], [240; 3])
            };
            fill(&mut screen, [34.0, 374.0], [top + 3.0, top + 50.0], plate);
            letters(
                &mut screen,
                [55.0, 55.0 + text],
                [top + 16.0, top + 37.0],
                ink,
            );
        }
        screen
    }

    fn pause_menu(top: f32, buttons: usize, selected: Option<usize>, text: f32) -> image::RgbImage {
        let mut screen = screen([30, 120, 60]);
        let bottom = top + BUTTON_PITCH * buttons as f32;
        fill(
            &mut screen,
            [745.0, 1175.0],
            [top - 78.0, bottom + 30.0],
            [35, 64, 107],
        );
        for i in 0..buttons {
            let top = top + BUTTON_PITCH * i as f32;
            let light = selected == Some(i);
            let (color, ink) = if light {
                (BUTTON_LIT[0], [0, 90, 150])
            } else {
                (BUTTON, [250; 3])
            };
            // A borda clara do botão, sobre um painel quase da mesma cor.
            let border = [top - 2.0, top + 41.0];
            fill(&mut screen, [780.0, 1141.0], border, [86, 129, 156]);
            fill(&mut screen, [780.0, 1141.0], [top, top + 39.0], color);
            letters(
                &mut screen,
                [960.0 - text / 2.0, 960.0 + text / 2.0],
                [top + 10.0, top + 29.0],
                ink,
            );
        }
        screen
    }

    /// (menu principal, pausa) em cada resolução.
    fn seen(screen: image::RgbImage) -> [(bool, bool); 3] {
        let screen = image::DynamicImage::from(screen);
        [1920, 1600, 1280].map(|width| {
            let (data, w, h) = capture(&screen, width, region);
            let main = is_main(&data, w, h);
            let (data, w, h) = capture(&screen, width, pause_region);
            (main, is_paused(&data, w, h))
        })
    }

    #[test]
    fn finds_the_main_menu_whatever_the_words() {
        for back in [[5; 3], [120, 90, 160], [250; 3]] {
            for text in [30.0, 110.0, 250.0] {
                for selected in [None, Some(0), Some(4)] {
                    let screen = main_menu(back, selected, text);
                    assert_eq!(
                        seen(screen),
                        [(true, false); 3],
                        "{back:?} {text} {selected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn finds_the_pause_menu_whatever_the_words() {
        for (top, buttons) in [(468.0, 4), (430.0, 5), (380.0, 7), (493.0, 3)] {
            for text in [40.0, 180.0, 320.0] {
                for selected in [None, Some(0), Some(buttons - 1)] {
                    let screen = pause_menu(top, buttons, selected, text);
                    assert_eq!(
                        seen(screen),
                        [(false, true); 3],
                        "{top} {text} {selected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn finds_the_pause_menu_with_an_orange_button() {
        // Poucos botões e o laranja no meio: não sobram três azuis seguidos.
        for (buttons, lit) in [(3, 2), (4, 1), (4, 2), (5, 2)] {
            let mut screen = pause_menu(468.0, buttons, None, 180.0);
            let top = 468.0 + BUTTON_PITCH * lit as f32;
            fill(&mut screen, [780.0, 1141.0], [top, top + 39.0], BUTTON_LIT[1]);
            assert_eq!(seen(screen), [(false, true); 3], "{buttons} {lit}");
        }
    }

    #[test]
    fn rejects_other_plates_and_buttons() {
        // Placas sem texto, e uma tela toda da cor dos botões.
        assert_eq!(seen(main_menu([90; 3], None, 0.0)), [(false, false); 3]);
        assert_eq!(seen(screen(BUTTON)), [(false, false); 3]);
        for lit in BUTTON_LIT {
            assert_eq!(seen(screen(lit)), [(false, false); 3]);
        }
        // Uma janela com menos botões não é a pausa.
        assert_eq!(
            seen(pause_menu(468.0, 2, Some(0), 100.0)),
            [(false, false); 3]
        );
    }

    /// `MENU_TELAS=a.png,b.png cargo test telas -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn telas() {
        for path in std::env::var("MENU_TELAS").unwrap().split(',') {
            let screen = image::open(path).unwrap();
            for width in [1920, 1600, 1280] {
                let (data, w, h) = capture(&screen, width, region);
                let main = is_main(&data, w, h);
                let (data, w, h) = capture(&screen, width, pause_region);
                let pause = is_paused(&data, w, h);
                println!("{path} {width}: menu {main} pausa {pause}");
            }
        }
    }
}
