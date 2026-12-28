//! Mostra o cartão sobre a janela do Rocket League.
//! Na partida ele só aparece ao trocar de música com o menu de pausa aberto;
//! fora dela, só no menu principal.
//! O jogo roda em XWayland (Proton), então uma janela X11 sem bordas e que
//! ignora o mouse consegue ficar por cima dele mesmo numa sessão Wayland.

use std::{
    error::Error,
    fs::File,
    io::Write,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use tiny_skia::Pixmap;
use x11rb::{
    connection::Connection,
    protocol::{
        shape::{self, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::RustConnection,
};

use crate::{
    card::{self, Fonts},
    engine::Shared,
    library,
    menu,
};

/// Medidas tiradas do vídeo do jogo (0,25 s, deslizando 37 px da direita).
const ENTER: f32 = 0.25;
const SLIDE: f32 = 37.0;
const LEAVE: f32 = 0.25;
/// Quanto tempo o cartão fica na partida e no menu principal.
const IN_MATCH: f32 = 5.0;
const IN_MENU: f32 = 10.0;
const MARGIN_RIGHT: f32 = 15.0;
const MARGIN_BOTTOM: f32 = 90.0;

pub fn start(shared: Shared) {
    thread::spawn(move || {
        if let Err(e) = run(&shared) {
            shared.lock().unwrap().error = format!("Aviso sobre o jogo indisponível: {e}");
        }
    });
}

/// Posição e tamanho da janela do jogo na tela.
#[derive(Clone, Copy)]
struct Area {
    window: Window,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
}

struct X {
    conn: RustConnection,
    root: Window,
    active_window: Atom,
    window: Window,
    gc: Gcontext,
}

impl X {
    fn open() -> Result<Self, Box<dyn Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[screen];
        let root = screen.root;
        // Visual de 32 bits, para ter transparência.
        let visual = screen
            .allowed_depths
            .iter()
            .find(|d| d.depth == 32)
            .and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR))
            .ok_or("sem suporte a transparência")?
            .visual_id;
        let colormap = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?;
        let window = conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colormap)
            .override_redirect(1);
        conn.create_window(
            32,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )?;
        // Área de clique vazia: o mouse passa direto para o jogo.
        conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, window, &CreateGCAux::new())?;
        let active_window = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
        conn.flush()?;
        Ok(Self {
            conn,
            root,
            active_window,
            window,
            gc,
        })
    }

    fn property(&self, window: Window, name: Atom) -> Option<Vec<u8>> {
        let reply = self
            .conn
            .get_property(false, window, name, AtomEnum::ANY, 0, 256)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value)
    }

    /// A área do jogo, só quando ele é a janela em foco.
    fn game_area(&self) -> Option<Area> {
        let active = self.property(self.root, self.active_window)?;
        let active = u32::from_ne_bytes(active.get(..4)?.try_into().ok()?);
        let class = self.property(active, AtomEnum::WM_CLASS.into())?;
        let name = self.property(active, AtomEnum::WM_NAME.into())?;
        // 252950 é o número do Rocket League na Steam, usado pelo Proton.
        if !class.starts_with(b"steam_app_252950") && !name.starts_with(b"Rocket League (") {
            return None;
        }
        let size = self.conn.get_geometry(active).ok()?.reply().ok()?;
        let at = self
            .conn
            .translate_coordinates(active, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some(Area {
            window: active,
            x: at.dst_x.into(),
            y: at.dst_y.into(),
            width: size.width,
            height: size.height,
        })
    }

    /// O menu principal (ou o de pausa, na partida) está na tela?
    /// `None` se não deu para capturar.
    fn on_menu(&self, area: Area, in_match: bool) -> Option<bool> {
        let (x, y, width, height) = if in_match {
            menu::pause_region(area.width)
        } else {
            menu::region(area.width)
        };
        let image = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, area.window, x, y, width, height, !0)
            .ok()?
            .reply()
            .ok()?;
        Some(if in_match {
            menu::is_paused(&image.data, width, height)
        } else {
            menu::is_main(&image.data, width, height)
        })
    }

    fn draw(
        &self,
        card: &Pixmap,
        area: Area,
        scale: f32,
        alpha: f32,
        offset: f32,
    ) -> Result<(), Box<dyn Error>> {
        let right = area.x as f32 + area.width as f32;
        let bottom = area.y as f32 + area.height as f32;
        let x = right - (MARGIN_RIGHT + card::WIDTH + card::PAD - offset) * scale;
        let y = bottom - (MARGIN_BOTTOM + card::HEIGHT + card::PAD) * scale;
        let aux = ConfigureWindowAux::new()
            .x(x.round() as i32)
            .y(y.round() as i32)
            .width(card.width())
            .height(card.height())
            .stack_mode(StackMode::ABOVE);
        self.conn.configure_window(self.window, &aux)?;
        self.conn.map_window(self.window)?;
        // O X espera BGRA; o desenho está em RGBA pré-multiplicado.
        let fade = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
        let data: Vec<u8> = card
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]].map(|c| (u32::from(c) * fade / 255) as u8))
            .collect();
        self.conn.put_image(
            ImageFormat::Z_PIXMAP,
            self.window,
            self.gc,
            card.width() as u16,
            card.height() as u16,
            0,
            0,
            0,
            32,
            &data,
        )?;
        self.conn.flush()?;
        Ok(())
    }

    fn hide(&self) -> Result<(), Box<dyn Error>> {
        self.conn.unmap_window(self.window)?;
        self.conn.flush()?;
        Ok(())
    }
}

/// Registro curto das trocas de tela, para descobrir por que o cartão não saiu.
fn note(log: &mut Option<File>, text: &str) {
    if let Some(log) = log {
        let _ = writeln!(log, "{text}");
    }
}

fn run(shared: &Shared) -> Result<(), Box<dyn Error>> {
    let x = X::open()?;
    let fonts = Fonts::load().ok_or("fontes do sistema não encontradas")?;
    let _ = std::fs::create_dir_all(library::data_dir());
    let mut log = File::create(library::data_dir().join("tela.log")).ok();

    let mut seen = 0;
    let mut song: Option<PathBuf> = None;
    let mut image: Option<(Pixmap, f32)> = None;
    // Menu reconhecido (principal ou pausa), e capturas seguidas sem ele.
    let mut on_menu = false;
    let mut doubt = 0;
    let mut was_in_match = false;
    let mut captured = Instant::now();
    let mut capture_failed = false;
    // Início do tempo de exibição, e da entrada e saída na tela.
    let mut since: Option<Instant> = None;
    let mut entered: Option<Instant> = None;
    let mut leaving: Option<Instant> = None;

    loop {
        let (now_playing, started, playing, in_match) = {
            let s = shared.lock().unwrap();
            (s.now_playing(), s.started, s.playing, s.in_match)
        };
        let area = x.game_area();

        if area.is_none() || in_match != was_in_match {
            was_in_match = in_match;
            on_menu = false;
            doubt = 0;
        }
        let mut opened = false;
        if let Some(area) = area
            && captured.elapsed() >= Duration::from_millis(100)
        {
            captured = Instant::now();
            let found = x.on_menu(area, in_match);
            if found.is_none() && !std::mem::replace(&mut capture_failed, true) {
                note(&mut log, "não consegui capturar a imagem do jogo");
            }
            let found = found.unwrap_or(false);
            if found == on_menu {
                doubt = 0;
            } else {
                doubt += 1;
                // A pausa vale na primeira captura, porque o R3 vem logo depois.
                // O resto espera duas, para não piscar nas transições.
                if doubt == 2 || (found && in_match) {
                    on_menu = found;
                    doubt = 0;
                    opened = on_menu;
                    note(
                        &mut log,
                        match (on_menu, in_match) {
                            (true, true) => "menu de pausa",
                            (true, false) => "menu principal",
                            _ => "saiu do menu",
                        },
                    );
                }
            }
        }
        shared.lock().unwrap().paused = on_menu && in_match;

        // Música nova, troca ou retomada: a animação começa de novo.
        let mut restart = false;
        if playing && started != seen {
            seen = started;
            song = now_playing;
            image = None;
            // Durante o jogo (sem a pausa) a troca não é anunciada.
            since = (!in_match || on_menu).then(Instant::now);
            restart = true;
        }
        // Ao entrar no menu principal, mostra a música atual.
        if opened && !in_match {
            since = Some(Instant::now());
            restart = true;
        }
        if restart {
            entered = None;
        }
        let limit = if in_match { IN_MATCH } else { IN_MENU };
        let wanted =
            playing && on_menu && since.is_some_and(|t| t.elapsed().as_secs_f32() < limit);
        // Fechou a pausa: o cartão não volta na próxima.
        if in_match && !on_menu {
            since = None;
        }

        let mut wait = Duration::from_millis(50);
        match (area, &song) {
            (Some(area), Some(path)) if playing && (wanted || entered.is_some()) => {
                let scale = area.width as f32 / 1920.0;
                if image.as_ref().is_none_or(|(_, s)| *s != scale) {
                    let game = shared.lock().unwrap().game_song(path).cloned();
                    let info = match game {
                        Some(song) => {
                            let image = song.art.cover.or(song.art.album_cover);
                            let cover = image.and_then(|p| card::game_cover(&p));
                            card::Info { title: song.title, cover }
                        }
                        None => card::read_info(path),
                    };
                    image = card::render(&info, &fonts, scale).map(|p| (p, scale));
                }
                if let Some((card, _)) = &image {
                    if wanted {
                        leaving = None;
                    } else {
                        leaving.get_or_insert_with(Instant::now);
                    }
                    // A animação conta a partir de quando o desenho fica pronto.
                    let enter = entered.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
                    let enter = (enter / ENTER).min(1.0);
                    let eased = 1.0 - (1.0 - enter).powi(3);
                    let leave = leaving.map_or(0.0, |t| t.elapsed().as_secs_f32() / LEAVE);
                    if leave >= 1.0 {
                        x.hide()?;
                        entered = None;
                        leaving = None;
                    } else {
                        x.draw(card, area, scale, eased - leave, SLIDE * (1.0 - eased + leave))?;
                        if enter < 1.0 || leave > 0.0 {
                            wait = Duration::from_millis(8);
                        }
                    }
                }
            }
            // Jogo fora de foco ou música parada: some na hora.
            _ => {
                if entered.take().is_some() || restart {
                    x.hide()?;
                }
                leaving = None;
            }
        }
        thread::sleep(wait);
    }
}
