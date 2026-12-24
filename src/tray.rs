//! Ícone na bandeja: só o menu "Fechar" encerra o aplicativo de verdade.

use ksni::{MenuItem, menu::StandardItem};

use crate::ui::Window;

pub struct Tray {
    pub window: Window,
    /// Tema do sistema: no escuro a nota é clara, no claro é escura.
    pub dark: bool,
}

/// Só a nota musical, na cor que contrasta com o tema.
fn tray_rgba(size: u32, dark: bool) -> Vec<u8> {
    let mut data = decode(include_bytes!("../assets/tray.png"), size);
    let shade = if dark { 0xf5 } else { 0x24 };
    data.chunks_exact_mut(4).for_each(|p| p[..3].fill(shade));
    data
}

/// O ícone de `assets/icon.svg` (nota musical soltando boost), em RGBA.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    decode(include_bytes!("../assets/icon.png"), size)
}

fn decode(png: &[u8], size: u32) -> Vec<u8> {
    image::load_from_memory(png)
        .expect("ícone embutido inválido")
        .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
        .into_raw()
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "rocket-music".into()
    }

    fn title(&self) -> String {
        "Rocket Music".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // Vários tamanhos para a barra escolher o mais nítido.
        [22, 32, 48, 64]
            .into_iter()
            .map(|size| {
                let mut data = tray_rgba(size, self.dark);
                // A bandeja espera ARGB.
                data.chunks_exact_mut(4).for_each(|p| p.rotate_right(1));
                ksni::Icon {
                    width: size as i32,
                    height: size as i32,
                    data,
                }
            })
            .collect()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.window.show();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Abrir".into(),
                activate: Box::new(|tray: &mut Self| tray.window.show()),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Fechar".into(),
                // As preferências são salvas a cada mudança, então pode sair direto.
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        ]
    }
}
