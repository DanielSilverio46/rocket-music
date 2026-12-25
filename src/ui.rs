//! Janela: lista de músicas com visual azul e laranja.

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

use eframe::egui::{self, Color32, RichText};

use crate::{
    engine::{Cmd, Shared, Snapshot},
    library,
};

const BACKGROUND: Color32 = Color32::from_rgb(8, 14, 32);
const PANEL: Color32 = Color32::from_rgb(16, 28, 58);
const BLUE: Color32 = Color32::from_rgb(20, 140, 255);
const ORANGE: Color32 = Color32::from_rgb(255, 140, 20);
const MUTED: Color32 = Color32::from_rgb(130, 150, 190);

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
}

fn theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.panel_fill = BACKGROUND;
        v.extreme_bg_color = PANEL;
        v.selection.bg_fill = BLUE;
        v.selection.stroke.color = Color32::WHITE;
        v.widgets.inactive.weak_bg_fill = PANEL;
        v.widgets.inactive.bg_fill = PANEL;
        v.widgets.hovered.weak_bg_fill = BLUE;
        v.widgets.active.weak_bg_fill = ORANGE;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
    });
}

fn pick(multiple: bool, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    // Em outra thread para não travar a janela enquanto o seletor está aberto.
    thread::spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter("Músicas MP3", &["mp3", "MP3"]);
        let files = if multiple {
            dialog.pick_files()
        } else {
            dialog.pick_file().map(|f| vec![f])
        };
        if let Some(files) = files {
            done(files);
        }
    });
}

fn status(ui: &mut egui::Ui, on: bool, text: &str) {
    let color = if on { BLUE } else { MUTED };
    ui.label(RichText::new(format!("● {text}")).color(color).small());
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext,
        tx: Sender<Cmd>,
        shared: Shared,
        window: Window,
    ) -> Self {
        theme(&cc.egui_ctx);
        let _ = window.ctx.set(cc.egui_ctx.clone());
        let name = shared.lock().unwrap().library.player_name.clone();
        Self {
            tx,
            shared,
            window,
            name,
        }
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    fn header(&self, ui: &mut egui::Ui, s: &Snapshot) {
        ui.horizontal(|ui| {
            let title = |t: &str, c| RichText::new(t).size(28.0).strong().italics().color(c);
            ui.label(title("ROCKET", BLUE));
            ui.label(title("MUSIC", ORANGE));
        });
        ui.horizontal(|ui| {
            status(ui, s.game_running, "Jogo");
            status(ui, s.api_connected, "Stats API");
            status(ui, s.controller, "Controle");
        });
        if !s.error.is_empty() {
            ui.colored_label(ORANGE, &s.error);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let now = match s.current {
            _ if s.goal_playing => "GOL!".to_owned(),
            Some(i) => s.library.songs.get(i).map(|p| library::title(p)).unwrap_or_default(),
            None => "Nada tocando".to_owned(),
        };
        ui.label(RichText::new(now).color(ORANGE).strong());
        ui.horizontal(|ui| {
            let play = if s.playing { "Pausar" } else { "Tocar" };
            if ui.button(play).clicked() {
                self.send(Cmd::TogglePause);
            }
            if ui.button("Pular").clicked() {
                self.send(Cmd::Next);
            }
            let mut shuffle = s.library.shuffle;
            if ui.checkbox(&mut shuffle, "Ordem aleatória").changed() {
                self.send(Cmd::SetShuffle(shuffle));
            }
            let mut normalize = s.library.normalize;
            if ui.checkbox(&mut normalize, "Normalizar volume").changed() {
                self.send(Cmd::SetNormalize(normalize));
            }
            let mut volume = s.library.volume;
            if ui
                .add(egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false).text("Volume"))
                .changed()
            {
                self.send(Cmd::SetVolume(volume));
            }
        });

        ui.separator();
        ui.label(RichText::new("MÚSICA DE GOL").color(BLUE).strong());
        ui.horizontal(|ui| match s.library.goal_songs.len() {
            0 => {
                ui.colored_label(MUTED, "Marque a bolinha à direita de uma música da lista.");
            }
            n => {
                if ui.button("Testar").clicked() {
                    self.send(Cmd::TestGoal);
                }
                ui.label(if n == 1 {
                    "1 música marcada".to_owned()
                } else {
                    format!("{n} músicas marcadas, sorteadas a cada gol")
                });
            }
        });
        ui.horizontal(|ui| {
            ui.label("Seu nome no jogo:");
            let hint = match s.detected_name.as_str() {
                "" => String::new(),
                name => format!("{name} (encontrado automaticamente)"),
            };
            let field = egui::TextEdit::singleline(&mut self.name).hint_text(hint);
            if ui.add(field).changed() {
                self.send(Cmd::SetPlayerName(self.name.clone()));
            }
        });
        if !s.last_scorer.is_empty() {
            ui.colored_label(MUTED, format!("Último gol: {}", s.last_scorer));
        }
    }

    fn songs(&self, ui: &mut egui::Ui, s: &Snapshot) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("SUAS MÚSICAS").color(BLUE).strong());
            if ui.button("Adicionar MP3…").clicked() {
                let tx = self.tx.clone();
                pick(true, move |files| {
                    let _ = tx.send(Cmd::Add(files));
                });
            }
        });
        if s.library.songs.is_empty() {
            ui.colored_label(MUTED, "Arraste seus arquivos MP3 para esta janela.");
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, path) in s.library.songs.iter().enumerate() {
                    self.song_row(ui, s, i, path);
                }
            });
    }

    /// Nome à esquerda e a bolinha de gol na extremidade direita da faixa.
    fn song_row(&self, ui: &mut egui::Ui, s: &Snapshot, i: usize, path: &Path) {
        let size = egui::vec2(ui.available_width(), 28.0);
        let right_to_left = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, right_to_left, |ui| {
            ui.add_space(12.0);
            if goal_dot(ui, s.library.goal_songs.iter().any(|p| p == path)) {
                self.send(Cmd::ToggleGoalSong(i));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if ui.small_button("✖").on_hover_text("Tirar da lista").clicked() {
                    self.send(Cmd::Remove(i));
                }
                let current = s.current == Some(i);
                let name = egui::Button::selectable(current, library::title(path)).truncate();
                if ui.add(name).clicked() {
                    self.send(Cmd::Play(i));
                }
            });
        });
    }
}

/// Bolinha que acende quando a música está marcada para o gol.
fn goal_dot(ui: &mut egui::Ui, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    let painter = ui.painter();
    if on {
        painter.circle_filled(rect.center(), 11.0, ORANGE.gamma_multiply(0.3));
        painter.circle_filled(rect.center(), 7.0, ORANGE);
    } else {
        let color = if response.hovered() { ORANGE } else { MUTED };
        painter.circle_stroke(rect.center(), 7.0, egui::Stroke::new(1.5, color));
    }
    response.on_hover_text("Tocar no gol").clicked()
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
        let snapshot = self.shared.lock().unwrap().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            self.header(ui, &snapshot);
            ui.separator();
            self.controls(ui, &snapshot);
            ui.separator();
            self.songs(ui, &snapshot);
        });
    }
}
