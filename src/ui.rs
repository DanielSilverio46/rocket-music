//! Janela do app, montada como um menu do Rocket League.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::Duration,
};

use eframe::egui::{self, Align2, Color32, FontData, FontFamily, Rect, Ui, pos2, vec2};

use crate::{
    engine::{Cmd, Shared, Snapshot},
    library,
    widgets::{self, RowAction},
};

const TABS: [&str; 4] = ["MÚSICAS", "GOL", "ÁUDIO", "CONEXÃO"];

/// Permite que a bandeja mostre a janela escondida.
#[derive(Clone, Default)]
pub struct Window {
    ctx: Arc<OnceLock<egui::Context>>,
    /// Sem bandeja não dá para esconder: fechar precisa encerrar.
    pub tray_available: Arc<AtomicBool>,
}

impl Window {
    pub fn show(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }
}

pub struct App {
    tx: Sender<Cmd>,
    shared: Shared,
    window: Window,
    name: String,
    tab: usize,
    /// Posição pedida ao arrastar a barra de rolagem.
    scroll_to: Option<f32>,
}

/// Jost ExtraBold para o nome no topo, e a sans serif do sistema no resto, com
/// japonês, chinês e coreano para os nomes das músicas. Sem os arquivos do
/// sistema, ficam as fontes do egui.
fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut read = |name: &str, path: &str| {
        let data = std::fs::read(Path::new("/usr/share/fonts").join(path)).ok()?;
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(data)));
        Some(name.to_owned())
    };
    let regular = read("texto", "truetype/noto/NotoSans-Regular.ttf");
    let bold = read(widgets::BOLD, "truetype/noto/NotoSans-Bold.ttf");
    let asian = read("asiatica", "opentype/noto/NotoSansCJK-Regular.ttc");
    let jost = include_bytes!("../assets/jost-extrabold.ttf");
    let data = Arc::new(FontData::from_static(jost));
    fonts.font_data.insert(widgets::TITLE.into(), data);

    let order = fonts.families.entry(FontFamily::Proportional).or_default();
    if let Some(name) = regular {
        order.insert(0, name);
    }
    order.extend(asian);
    let mut heavy = order.clone();
    if let Some(name) = bold {
        heavy.insert(0, name);
    }
    let mut title = heavy.clone();
    title.insert(0, widgets::TITLE.into());
    fonts.families.insert(FontFamily::Name(widgets::BOLD.into()), heavy);
    fonts.families.insert(FontFamily::Name(widgets::TITLE.into()), title);
    ctx.set_fonts(fonts);
}

fn pick(done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    // Em outra thread para não travar a janela enquanto o seletor está aberto.
    thread::spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter("Músicas MP3", &["mp3", "MP3"]);
        if let Some(files) = dialog.pick_files() {
            done(files);
        }
    });
}

/// Linha de opção: nome à direita da coluna da esquerda, controle à direita dela.
fn option_row(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), egui::Sense::hover());
    let split = rect.left() + rect.width() * 0.46;
    let at = pos2(split - 10.0, rect.center().y);
    let max = split - rect.left() - 20.0;
    widgets::text(ui.painter(), at, Align2::RIGHT_CENTER, label, 17.0, widgets::LABEL, max);
    let area = Rect::from_min_max(pos2(split + 10.0, rect.top()), rect.max);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    // A linha já foi reservada: o controle não empurra as próximas.
    let builder = egui::UiBuilder::new().max_rect(area).layout(layout).id_salt(label);
    control(&mut ui.new_child(builder));
}

fn value(ui: &mut Ui, text: &str) {
    let area = ui.max_rect();
    let at = area.left_center();
    let color = Color32::WHITE;
    widgets::text(ui.painter(), at, Align2::LEFT_CENTER, text, 17.0, color, area.width());
}

fn section(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::hover());
    let (at, color) = (rect.center(), widgets::BLUE_TEXT);
    widgets::caps(ui.painter(), at, Align2::CENTER_CENTER, text, 15.5, color);
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext,
        tx: Sender<Cmd>,
        shared: Shared,
        window: Window,
    ) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        fonts(&cc.egui_ctx);
        let _ = window.ctx.set(cc.egui_ctx.clone());
        let name = shared.lock().unwrap().library.player_name.clone();
        Self {
            tx,
            shared,
            window,
            name,
            tab: 0,
            scroll_to: None,
        }
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    fn songs(&mut self, ui: &mut Ui, s: &Snapshot) {
        let count = match s.library.songs.len() {
            1 => "1 MÚSICA".to_owned(),
            n => format!("{n} MÚSICAS"),
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(160.0, 38.0), egui::Sense::hover());
            let at = rect.left_center() + vec2(6.0, 0.0);
            let align = Align2::LEFT_CENTER;
            widgets::caps(ui.painter(), at, align, &count, 17.0, widgets::BLUE_TEXT);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if widgets::button(ui, "ADICIONAR MP3", 0.0).clicked() {
                    let tx = self.tx.clone();
                    pick(move |files| {
                        let _ = tx.send(Cmd::Add(files));
                    });
                }
            });
        });
        ui.add_space(6.0);
        let area = ui.available_rect_before_wrap();
        if s.library.songs.is_empty() {
            let text = "Arraste seus arquivos MP3 para esta janela.";
            let (at, max) = (area.center(), area.width());
            let color = widgets::LABEL;
            widgets::text(ui.painter(), at, Align2::CENTER_CENTER, text, 18.0, color, max);
            return;
        }

        let list = Rect::from_min_max(area.min, pos2(area.right() - 28.0, area.bottom()));
        let bar = Rect::from_min_max(pos2(area.right() - 20.0, area.top() + 3.0), area.max);
        let bar = bar.with_max_x(bar.left() + 16.0).with_max_y(area.bottom() - 3.0);
        let output = ui
            .scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let hidden = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
                let mut scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(hidden);
                if let Some(offset) = self.scroll_to.take() {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll.show(ui, |ui| {
                    ui.add_space(3.0);
                    for (i, path) in s.library.songs.iter().enumerate() {
                        let goal = s.library.goal_songs.contains(path);
                        let current = s.current == Some(i);
                        match widgets::song_row(ui, &library::title(path), current, goal) {
                            Some(RowAction::Play) => self.send(Cmd::Play(i)),
                            Some(RowAction::ToggleGoal) => self.send(Cmd::ToggleGoalSong(i)),
                            Some(RowAction::Remove) => self.send(Cmd::Remove(i)),
                            None => {}
                        }
                    }
                    ui.add_space(3.0);
                })
            })
            .inner;
        let (offset, content) = (output.state.clamped_offset().y, output.content_size.y);
        self.scroll_to = widgets::scroll_bar(ui, bar, offset, content);
    }

    fn goal(&mut self, ui: &mut Ui, s: &Snapshot) {
        ui.add_space(8.0);
        section(ui, "MÚSICA DE GOL");
        let count = match s.library.goal_songs.len() {
            0 => "Nenhuma: acenda a bolinha na lista".to_owned(),
            1 => "1 música".to_owned(),
            n => format!("{n} músicas, sorteadas a cada gol"),
        };
        option_row(ui, "MÚSICAS MARCADAS", |ui| value(ui, &count));
        option_row(ui, "SEU NOME NO JOGO", |ui| {
            let hint = match s.detected_name.as_str() {
                "" => String::new(),
                name => format!("{name} (automático)"),
            };
            let width = ui.available_width().min(320.0);
            if widgets::field(ui, &mut self.name, &hint, width).changed() {
                self.send(Cmd::SetPlayerName(self.name.clone()));
            }
        });
        let last = match s.last_scorer.as_str() {
            "" => "Nenhum ainda",
            name => name,
        };
        option_row(ui, "ÚLTIMO GOL", |ui| value(ui, last));
        ui.add_space(14.0);
        ui.vertical_centered(|ui| {
            if widgets::text_button(ui, "TESTAR MÚSICA DE GOL", 340.0).clicked() {
                self.send(Cmd::TestGoal);
            }
        });
    }

    fn audio(&self, ui: &mut Ui, s: &Snapshot) {
        ui.add_space(12.0);
        option_row(ui, "VOLUME DAS MÚSICAS", |ui| {
            let mut volume = s.library.volume;
            if widgets::slider(ui, &mut volume, "Volume").changed() {
                self.send(Cmd::SetVolume(volume));
            }
        });
        option_row(ui, "ORDEM DAS MÚSICAS", |ui| {
            let selected = usize::from(!s.library.shuffle);
            let options = ["Aleatória", "Sequencial"];
            if let Some(i) = widgets::dropdown(ui, &options, selected, "Ordem") {
                self.send(Cmd::SetShuffle(i == 0));
            }
        });
        option_row(ui, "NORMALIZAR VOLUME", |ui| {
            let on = s.library.normalize;
            if widgets::checkbox(ui, on, "Normalizar volume").clicked() {
                self.send(Cmd::SetNormalize(!on));
            }
        });
    }

    fn connection(&self, ui: &mut Ui, s: &Snapshot) {
        ui.add_space(12.0);
        for (label, on) in [
            ("ROCKET LEAGUE ABERTO", s.game_running),
            ("STATS API CONECTADA", s.api_connected),
            ("CONTROLE ENCONTRADO", s.controller),
        ] {
            option_row(ui, label, |ui| widgets::indicator(ui, on));
        }
    }

    /// Botões de baixo e, à direita, o que está tocando.
    fn footer(&self, ui: &mut Ui, s: &Snapshot) {
        ui.spacing_mut().item_spacing.x = 14.0;
        let play = if s.playing { "PAUSAR" } else { "TOCAR" };
        if widgets::button(ui, play, 112.0).clicked() {
            self.send(Cmd::TogglePause);
        }
        if widgets::button(ui, "PULAR", 112.0).clicked() {
            self.send(Cmd::Next);
        }
        let area = ui.available_rect_before_wrap();
        let at = area.right_center();
        let max = area.width() - 20.0;
        let align = Align2::RIGHT_CENTER;
        if !s.error.is_empty() {
            widgets::text(ui.painter(), at, align, &s.error, 15.0, widgets::GOLD, max);
            return;
        }
        let (label, title) = match s.now_playing() {
            Some(path) if s.goal_playing => ("MÚSICA DE GOL", library::title(&path)),
            Some(path) if s.playing => ("TOCANDO AGORA", library::title(&path)),
            Some(path) => ("EM PAUSA", library::title(&path)),
            None => ("", "Nada tocando".to_owned()),
        };
        let label_at = pos2(at.x, at.y - 11.0);
        widgets::caps(ui.painter(), label_at, align, label, 12.0, widgets::BLUE_TEXT);
        let at = at + vec2(0.0, 8.0);
        widgets::text(ui.painter(), at, align, &title, 17.0, Color32::WHITE, max);
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested())
            && self.window.tray_available.load(Ordering::Relaxed)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.send(Cmd::Add(dropped));
        }
        // O estado muda em outras threads; redesenha de tempos em tempos.
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let s = self.shared.lock().unwrap().clone();
        let all = ui.max_rect();
        widgets::backdrop(ui.painter(), all, "ROCKET MUSIC");

        let inner = all.shrink2(vec2(14.0, 0.0));
        let panel = Rect::from_min_max(
            pos2(inner.left(), all.top() + 120.0),
            pos2(inner.right(), all.bottom() - 76.0),
        );
        widgets::panel(ui.painter(), panel);
        let row = Rect::from_min_size(
            pos2(inner.left(), all.top() + 78.0),
            vec2(inner.width(), widgets::BUTTON_HEIGHT),
        );
        self.tab = widgets::tabs(ui, row, &TABS, self.tab);

        let content = panel.shrink2(vec2(18.0, 16.0)).with_min_y(panel.top() + 22.0);
        let page = egui::UiBuilder::new().max_rect(content).id_salt(self.tab);
        ui.scope_builder(page, |ui| match self.tab {
            0 => self.songs(ui, &s),
            1 => self.goal(ui, &s),
            2 => self.audio(ui, &s),
            _ => self.connection(ui, &s),
        });

        let bottom = Rect::from_min_max(
            pos2(inner.left() + 12.0, panel.bottom() + 14.0),
            pos2(inner.right() - 6.0, all.bottom() - 14.0),
        );
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let page = egui::UiBuilder::new().max_rect(bottom).layout(layout);
        ui.scope_builder(page, |ui| self.footer(ui, &s));
    }
}
