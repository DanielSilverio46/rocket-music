//! Janela do app, montada como o menu principal do Rocket League: páginas à esquerda,
//! conteúdo à direita e, embaixo, o que está tocando com o medidor de boost.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align2, Color32, FontData, FontFamily, Rect, Ui, emath::easing, pos2, vec2,
};

use crate::{
    albums::{self, Entry},
    beat::Level,
    card,
    download::{self, Downloads, Pending, Stage},
    engine::{Cmd, Shared, Snapshot},
    metadata,
    spectrum::Spectrum,
    tracks::{self, Track, Tracks},
    widgets::{self, Boost, Item, RowAction, Tone},
};

const SONGS: usize = 0;
const GOAL: usize = 1;
const DOWNLOAD: usize = 2;
const PAGES: [&str; 4] = ["MÚSICAS", "GOL", "BAIXAR", "AJUSTES"];
/// Largura do menu da esquerda.
const MENU: f32 = 216.0;
/// Do pé da janela ao alto da faixa de baixo.
const DECK: f32 = 88.0;

/// Permite que a bandeja mostre a janela escondida.
#[derive(Clone, Default)]
pub struct Window {
    ctx: Arc<OnceLock<egui::Context>>,
    /// Sem bandeja não dá para esconder: fechar precisa encerrar.
    pub tray_available: Arc<AtomicBool>,
    quitting: Arc<AtomicBool>,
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

    /// Encerra o app pela thread da janela: sair direto daqui desmonta o driver de
    /// vídeo com um quadro ainda sendo desenhado, e o programa cai.
    pub fn quit(&self) {
        let Some(ctx) = self.ctx.get() else {
            std::process::exit(0);
        };
        self.quitting.store(true, Ordering::Relaxed);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
        // Se a janela não responder, sai assim mesmo. Tudo já foi salvo a cada mudança.
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(3));
            std::process::exit(0);
        });
    }
}

pub struct App {
    tx: Sender<Cmd>,
    shared: Shared,
    window: Window,
    name: String,
    page: usize,
    tracks: Tracks,
    /// Álbuns abertos na lista.
    open: HashSet<String>,
    /// Primeiro quadro, para a entrada do menu.
    opened: Option<Instant>,
    /// Última troca de página e começo da última música de gol.
    turned: Option<Instant>,
    scored: Option<Instant>,
    flame: Flame,
    /// Posição pedida ao arrastar a barra de rolagem.
    scroll_to: Option<f32>,
    downloads: Downloads,
    link: String,
    /// Havia um download em andamento no último quadro.
    busy: bool,
    form: Option<Form>,
}

/// Acompanha a música quadro a quadro, para o fogo do medidor seguir a batida.
#[derive(Default)]
struct Flame {
    /// O que sai agora nos alto-falantes, em segundos de música.
    playhead: f32,
    last: Option<Instant>,
    level: Level,
    burn: f32,
    /// Quanto o medidor mostra, de 0 a 1.
    fuel: f32,
    spectrum: Spectrum,
}

impl Flame {
    /// O áudio é preparado este tanto antes de sair.
    const DELAY: f32 = 0.08;

    /// Tempo para o medidor encher do zero, quando entra outra música.
    const REFILL: f32 = 0.35;

    /// Devolve se é preciso desenhar de novo logo.
    fn follow(&mut self, s: &Snapshot, live: bool) -> bool {
        let step = self.last.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f32());
        let left = s.length.map_or(0.0, |l| {
            1.0 - (s.position.as_secs_f32() / l.as_secs_f32().max(0.001)).min(1.0)
        });
        self.fuel = if live { refill(self.fuel, left, step) } else { left };
        if !live {
            self.level = Level::default();
            return self.spectrum.fall(step);
        }
        self.playhead = follow(self.playhead, s.position.as_secs_f32() - Self::DELAY, step);
        self.level = s.beat.at(self.playhead);
        self.spectrum.follow(&s.beat, self.playhead, step.min(0.1));
        self.burn += step.min(0.1) * (0.45 + 0.6 * self.level.energy + 2.2 * self.level.kick);
        true
    }
}

/// Vai depressa até o que falta da música, em vez de pular.
fn refill(fuel: f32, left: f32, step: f32) -> f32 {
    let most = step / Flame::REFILL;
    fuel + (left - fuel).clamp(-most, most)
}

/// Anda com o relógio e corrige aos poucos: a posição informada vem em saltos.
fn follow(playhead: f32, reported: f32, step: f32) -> f32 {
    let next = playhead + step;
    let off = reported - next;
    if off.abs() > 0.25 { reported } else { next + off * (step * 4.0).min(1.0) }
}

/// Dados que o usuário completa quando a busca não encontra a música.
struct Form {
    pending: Pending,
    name: String,
    cover: Option<Vec<u8>>,
    texture: Option<egui::TextureHandle>,
    /// Imagem que chegou do seletor de arquivos; `None` dentro se não abriu.
    picked: Arc<Mutex<Option<Option<Vec<u8>>>>>,
    error: String,
}

impl Form {
    fn new(ctx: &egui::Context, mut pending: Pending) -> Self {
        let cover = pending.cover.take();
        let mut form = Self {
            name: pending.name.clone(),
            pending,
            cover: None,
            texture: None,
            picked: Arc::default(),
            error: String::new(),
        };
        form.set_cover(ctx, cover);
        form
    }

    fn set_cover(&mut self, ctx: &egui::Context, data: Option<Vec<u8>>) {
        let Some((data, image)) = data.and_then(|d| card::square_cover(&d).map(|i| (d, i))) else {
            return;
        };
        let size = [image.width() as usize, image.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &image);
        self.texture = Some(ctx.load_texture("capa", image, tracks::COVER));
        self.cover = Some(data);
    }

    fn pick_cover(&self) {
        let picked = self.picked.clone();
        thread::spawn(move || {
            let types = ["jpg", "jpeg", "png", "webp", "JPG", "JPEG", "PNG", "WEBP"];
            if let Some(file) = rfd::FileDialog::new().add_filter("Imagens", &types).pick_file() {
                let data = std::fs::read(file).ok().and_then(|d| metadata::to_jpeg(&d));
                *picked.lock().unwrap() = Some(data);
            }
        });
    }
}

/// Jost ExtraBold para o nome do app e a Ubuntu, a mesma do cartão sobre o jogo,
/// no resto. A Noto completa com japonês, chinês e coreano para os nomes das músicas.
/// Sem os arquivos do sistema, ficam as fontes do egui.
fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut read = |name: &str, path: &str| {
        let data = std::fs::read(Path::new("/usr/share/fonts").join(path)).ok()?;
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(data)));
        Some(name.to_owned())
    };
    let ubuntu = read("ubuntu", "truetype/ubuntu/Ubuntu[wdth,wght].ttf")
        .or_else(|| read("ubuntu", "truetype/ubuntu/Ubuntu-R.ttf"));
    let noto = read("noto", "truetype/noto/NotoSans-Regular.ttf");
    let asian = read("asiatica", "opentype/noto/NotoSansCJK-Regular.ttc");
    let jost = include_bytes!("../assets/jost-extrabold.ttf");
    let data = Arc::new(FontData::from_static(jost));
    fonts.font_data.insert(widgets::TITLE.into(), data);

    let order = fonts.families.entry(FontFamily::Proportional).or_default();
    order.splice(0..0, ubuntu.into_iter().chain(noto));
    order.extend(asian);
    let mut title = order.clone();
    title.insert(0, widgets::TITLE.into());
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

/// Linha de opção: nome e explicação à esquerda, controle numa coluna fixa.
fn option_row(ui: &mut Ui, label: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    const HEIGHT: f32 = 44.0;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let split = rect.left() + (rect.width() * 0.46).min(270.0);
    let max = split - rect.left() - 16.0;
    let y = rect.center().y - if hint.is_empty() { 0.0 } else { 9.0 };
    let align = Align2::LEFT_CENTER;
    let at = pos2(rect.left(), y);
    widgets::text(ui.painter(), at, align, label, 16.0, Color32::WHITE, max);
    let at = pos2(rect.left(), y + 19.0);
    widgets::text(ui.painter(), at, align, hint, 13.0, widgets::LABEL, max);
    let area = Rect::from_min_max(pos2(split, rect.top()), rect.max);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    // A linha já foi reservada: o controle não empurra as próximas.
    let builder = egui::UiBuilder::new().max_rect(area).layout(layout).id_salt(label);
    control(&mut ui.new_child(builder));
}

fn value(ui: &mut Ui, text: &str) {
    let area = ui.max_rect();
    let (at, align) = (area.left_center(), Align2::LEFT_CENTER);
    widgets::text(ui.painter(), at, align, text, 16.0, Color32::WHITE, area.width());
}

/// Texto corrido, com quebra de linha.
fn message(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(egui::RichText::new(text).size(16.0).color(color));
}

/// Botão no alto da página, encostado à direita.
fn page_button(ui: &mut Ui, page: Rect, label: &str, tone: Tone) -> bool {
    let size = vec2(widgets::button_width(label), widgets::BUTTON_HEIGHT);
    let place = Rect::from_min_size(pos2(page.right() - size.x, page.top() - 62.0), size);
    let builder = egui::UiBuilder::new().max_rect(place).id_salt("acao");
    widgets::button(&mut ui.new_child(builder), label, 0.0, tone).clicked()
}

/// De 0 a 1, com desaceleração, em `time` segundos desde `start`.
fn eased(start: Option<Instant>, time: f32) -> f32 {
    match start {
        Some(start) if widgets::secs(time) > 0.0 => {
            easing::cubic_out((start.elapsed().as_secs_f32() / time).min(1.0))
        }
        _ => 1.0,
    }
}

fn clock(time: Duration) -> String {
    let secs = time.as_secs();
    format!("{}:{:02}", secs / 60, secs % 60)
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
            downloads: Downloads::new(tx.clone()),
            link: String::new(),
            busy: false,
            form: None,
            tx,
            shared,
            window,
            name,
            page: SONGS,
            tracks: Tracks::new(&cc.egui_ctx),
            open: HashSet::new(),
            opened: None,
            turned: None,
            scored: None,
            flame: Flame::default(),
            scroll_to: None,
        }
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Os dados das músicas do jogo já vêm com elas; os outros são lidos do arquivo.
    fn track(&mut self, s: &Snapshot, path: &Path) -> Arc<Track> {
        match s.game_song(path) {
            Some(song) => {
                let image = song.art.cover.as_ref().or(song.art.album_cover.as_ref());
                Arc::new(Track {
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    album: albums::Tagged { name: song.art.album.clone(), group: String::new() },
                    cover: image.and_then(|p| self.tracks.get(p).cover.clone()),
                })
            }
            None => self.tracks.get(path),
        }
    }

    fn turn_to(&mut self, page: usize) {
        if page != self.page {
            self.page = page;
            self.turned = Some(Instant::now());
        }
    }

    fn add_files(&self) {
        let tx = self.tx.clone();
        pick(move |files| {
            let _ = tx.send(Cmd::Add(files));
        });
    }

    fn songs(&mut self, ui: &mut Ui, s: &Snapshot) {
        let area = ui.available_rect_before_wrap();
        if s.library.songs.is_empty() && s.game_songs().is_empty() {
            message(ui, "Sua lista está vazia.", Color32::WHITE);
            let text = "Arraste arquivos MP3 para esta janela ou baixe uma música pelo link.";
            message(ui, text, widgets::LABEL);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if widgets::button(ui, "ADICIONAR MP3", 0.0, Tone::Blue).clicked() {
                    self.add_files();
                }
                if widgets::button(ui, "BAIXAR PELO LINK", 0.0, Tone::Blue).clicked() {
                    self.turn_to(DOWNLOAD);
                }
            });
            return;
        }
        if page_button(ui, area, "ADICIONAR MP3", Tone::Blue) {
            self.add_files();
        }

        let list = area.with_max_x(area.right() - 18.0);
        let bar = area.with_min_x(area.right() - 7.0);
        let sounding = s.now_playing();
        let output = ui
            .scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                let hidden = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
                let mut scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(hidden);
                if let Some(offset) = self.scroll_to.take() {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll.show(ui, |ui| {
                    self.library_songs(ui, s, sounding.as_deref());
                    if s.game_songs().is_empty() {
                        return;
                    }
                    if !s.library.songs.is_empty() {
                        ui.add_space(10.0);
                    }
                    widgets::heading(ui, "DO ROCKET LEAGUE");
                    self.rocket_league_songs(ui, s, sounding.as_deref());
                })
            })
            .inner;
        let (offset, content) = (output.state.clamped_offset().y, output.content_size.y);
        self.scroll_to = widgets::scroll_bar(ui, bar, offset, content);
    }

    /// As músicas da lista, com as de um mesmo álbum dentro da caixa dele.
    fn library_songs(&mut self, ui: &mut Ui, s: &Snapshot, sounding: Option<&Path>) {
        let songs = &s.library.songs;
        let tracks: Vec<_> = songs.iter().map(|path| self.tracks.get(path)).collect();
        let row = |i: usize| widgets::Row {
            title: &tracks[i].title,
            artist: &tracks[i].artist,
            cover: tracks[i].cover.as_ref(),
            current: sounding == Some(&songs[i]),
            goal: Some(s.library.goal_songs.contains(&songs[i])),
        };
        let act = |app: &Self, i: usize, action| match action {
            RowAction::Play => app.send(Cmd::Play(songs[i].clone())),
            RowAction::ToggleGoal => app.send(Cmd::ToggleGoalSong(i)),
            RowAction::Remove => app.send(Cmd::Remove(i)),
        };
        for entry in albums::arrange(tracks.iter().map(|t| &t.album)) {
            match entry {
                Entry::Song(i) => {
                    if let Some(action) = widgets::song_row(ui, &row(i)) {
                        act(self, i, action);
                    }
                }
                Entry::Album { key, name, songs: inside } => {
                    let rows: Vec<_> = inside.iter().map(|&i| row(i)).collect();
                    let album = widgets::Album {
                        name: &name,
                        cover: inside.iter().find_map(|&i| tracks[i].cover.as_ref()),
                        current: rows.iter().any(|r| r.current),
                        open: self.open.contains(&key),
                        playing: s.playing || s.goal_playing,
                        // A mesma batida que mexe o medidor de boost.
                        pulse: self.flame.level,
                    };
                    match widgets::album_box(ui, &key, &album, &rows) {
                        Some(widgets::AlbumAction::Toggle) => {
                            if !self.open.remove(&key) {
                                self.open.insert(key);
                            }
                            ui.ctx().request_repaint();
                        }
                        Some(widgets::AlbumAction::Song(at, action)) => act(self, inside[at], action),
                        None => {}
                    }
                }
            }
        }
    }

    /// As músicas do jogo, nas caixas dos álbuns que o próprio jogo informa.
    fn rocket_league_songs(&mut self, ui: &mut Ui, s: &Snapshot, sounding: Option<&Path>) {
        let songs = s.game_songs();
        let tracks: Vec<_> = songs.iter().map(|song| self.track(s, &song.path)).collect();
        let row = |i: usize| widgets::Row {
            title: &tracks[i].title,
            artist: &tracks[i].artist,
            cover: tracks[i].cover.as_ref(),
            current: sounding == Some(&songs[i].path),
            goal: None,
        };
        let play = |app: &Self, i: usize| app.send(Cmd::Play(songs[i].path.clone()));
        for entry in albums::arrange(tracks.iter().map(|t| &t.album)) {
            match entry {
                Entry::Song(i) => {
                    if widgets::song_row(ui, &row(i)).is_some() {
                        play(self, i);
                    }
                }
                Entry::Album { key, name, songs: inside } => {
                    // Um álbum seu com o mesmo nome abre e fecha à parte.
                    let key = format!("jogo:{key}");
                    let rows: Vec<_> = inside.iter().map(|&i| row(i)).collect();
                    let own = inside.iter().find_map(|&i| songs[i].art.album_cover.as_ref());
                    let own = own.and_then(|p| self.tracks.get(p).cover.clone());
                    let album = widgets::Album {
                        name: &name,
                        cover: own.as_ref().or_else(|| rows.iter().find_map(|r| r.cover)),
                        current: rows.iter().any(|r| r.current),
                        open: self.open.contains(&key),
                        playing: s.playing || s.goal_playing,
                        pulse: self.flame.level,
                    };
                    match widgets::album_box(ui, &key, &album, &rows) {
                        Some(widgets::AlbumAction::Toggle) => {
                            if !self.open.remove(&key) {
                                self.open.insert(key);
                            }
                            ui.ctx().request_repaint();
                        }
                        Some(widgets::AlbumAction::Song(at, _)) => play(self, inside[at]),
                        None => {}
                    }
                }
            }
        }
    }

    fn goal(&mut self, ui: &mut Ui, s: &Snapshot) {
        const GAP: f32 = 10.0;
        let area = ui.available_rect_before_wrap();
        let marked = &s.library.goal_songs;
        if marked.is_empty() {
            message(ui, "Nenhuma música marcada para o gol.", Color32::WHITE);
            let text = "Na lista, acenda a bolinha na ponta direita da música que deve tocar.";
            message(ui, text, widgets::LABEL);
            ui.add_space(14.0);
            if widgets::button(ui, "ESCOLHER NA LISTA", 0.0, Tone::Blue).clicked() {
                self.turn_to(SONGS);
            }
        } else {
            if page_button(ui, area, "TESTAR GOL", Tone::Goal) {
                self.send(Cmd::TestGoal);
            }
            let text = match marked.len() {
                1 => "Esta toca quando você marca um gol.",
                _ => "Uma destas é sorteada quando você marca um gol.",
            };
            message(ui, text, widgets::LABEL);
        }
        ui.add_space(12.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width() - 12.0;
            ui.set_max_width(width);
            // Tantos cartões por linha quantos couberem com uma largura boa.
            let columns = ((width + GAP) / (150.0 + GAP)).floor().max(1.0);
            let card = ((width + GAP) / columns - GAP).min(190.0);
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            ui.horizontal_wrapped(|ui| {
                for path in marked {
                    let track = self.tracks.get(path);
                    let size = vec2(card, 136.0);
                    let clicked =
                        widgets::goal_card(ui, &track.title, track.cover.as_ref(), size).clicked();
                    let index = s.library.songs.iter().position(|song| song == path);
                    if let (true, Some(i)) = (clicked, index) {
                        self.send(Cmd::ToggleGoalSong(i));
                    }
                }
            });
            ui.add_space(8.0);
            option_row(ui, "Seu nome no jogo", "Para saber quais gols são seus", |ui| {
                let hint = match s.detected_name.as_str() {
                    "" => "Digite como aparece no placar".to_owned(),
                    name => format!("{name} (automático)"),
                };
                let width = ui.available_width().min(300.0);
                if widgets::field(ui, &mut self.name, &hint, width).changed() {
                    self.send(Cmd::SetPlayerName(self.name.clone()));
                }
            });
            let last = match s.last_scorer.as_str() {
                "" => "Nenhum ainda",
                name => name,
            };
            option_row(ui, "Último gol da partida", "", |ui| value(ui, last));
        });
    }

    fn download(&mut self, ui: &mut Ui) {
        const BUTTON: f32 = 128.0;
        let missing = download::missing();
        let mut start = false;
        // O formulário assume o que foi baixado.
        {
            let mut stage = self.downloads.stage.lock().unwrap();
            if matches!(*stage, Stage::Review(_))
                && let Stage::Review(pending) = std::mem::take(&mut *stage)
            {
                self.form = Some(Form::new(ui.ctx(), pending));
            }
        }
        let (working, done) = {
            let stage = self.downloads.stage.lock().unwrap();
            (matches!(*stage, Stage::Working(..)), matches!(*stage, Stage::Done(_)))
        };
        // Com erro o link fica, para tentar de novo.
        if self.busy && done {
            self.link.clear();
        }
        self.busy = working;
        let free = !working && self.form.is_none() && missing.is_none();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.set_min_height(widgets::BUTTON_HEIGHT);
            let width = ui.available_width() - BUTTON - 10.0;
            let field = widgets::field(ui, &mut self.link, "youtube.com", width);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_enabled_ui(free, |ui| {
                start = widgets::button(ui, "BAIXAR", BUTTON, Tone::Blue).clicked() || (enter && free);
            });
        });
        if start {
            self.downloads.start(&self.link);
        }
        ui.add_space(14.0);

        if let Some(missing) = missing {
            message(ui, missing.text, widgets::GOLD);
            ui.add_space(8.0);
            widgets::commands(ui, missing.commands, ui.available_width());
            ui.add_space(10.0);
            if widgets::button(ui, "COPIAR COMANDOS", 0.0, Tone::Blue).clicked() {
                ui.ctx().copy_text(missing.commands.join("\n"));
            }
            return;
        }
        if self.form.is_some() {
            self.song_form(ui);
            return;
        }
        match &*self.downloads.stage.lock().unwrap() {
            Stage::Working(text, done) => {
                let percent = done.map(|d| format!(" {:.0}%", d * 100.0)).unwrap_or_default();
                message(ui, &format!("{text}{percent}"), Color32::WHITE);
                ui.add_space(8.0);
                widgets::progress(ui, *done, ui.available_width());
            }
            Stage::Done(title) => {
                message(ui, &format!("Adicionada à lista: {title}"), Color32::WHITE);
            }
            Stage::Failed(error) => message(ui, error, widgets::GOLD),
            Stage::Idle | Stage::Review(_) => {
                let text = "Cole o link de um vídeo. O áudio vira MP3 e entra na sua lista \
                    com título, artista e capa.";
                message(ui, text, widgets::LABEL);
            }
        }
    }

    /// Capa e nome do cartão, com o SALVAR embaixo, perto do canto direito.
    fn song_form(&mut self, ui: &mut Ui) {
        const COVER: f32 = 118.0;
        let Some(form) = &mut self.form else {
            return;
        };
        let picked = form.picked.lock().unwrap().take();
        match picked {
            Some(None) => form.error = "Não consegui abrir esta imagem.".into(),
            Some(data) => {
                form.error.clear();
                form.set_cover(ui.ctx(), data);
            }
            None => {}
        }
        let area = ui.available_rect_before_wrap();
        message(ui, form.pending.reason, widgets::GOLD);
        ui.add_space(14.0);
        let (row, _) = ui.allocate_exact_size(vec2(area.width(), COVER), egui::Sense::hover());
        let builder = egui::UiBuilder::new().max_rect(row).id_salt("capa");
        let mut place = ui.new_child(builder);
        let frame = widgets::picture(&mut place, form.texture.as_ref(), COVER, "Imagem");
        let beside = row.with_min_x(row.left() + COVER + 20.0);
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(beside).id_salt("dados"));
        side.label(egui::RichText::new("Nome da música").size(13.0).color(widgets::LABEL));
        let width = beside.width();
        widgets::field(&mut side, &mut form.name, &form.pending.name, width);
        side.add_space(10.0);
        let button = widgets::button(&mut side, "ESCOLHER IMAGEM", 0.0, Tone::Blue);
        if frame.clicked() || button.clicked() {
            form.pick_cover();
        }

        let size = vec2(140.0, widgets::BUTTON_HEIGHT);
        let corner = area.right_bottom() - vec2(60.0, 4.0);
        let place = Rect::from_min_size(corner - size, size);
        let error = pos2(place.left() - 16.0, place.center().y);
        let (max, align) = (error.x - area.left(), Align2::RIGHT_CENTER);
        widgets::text(ui.painter(), error, align, &form.error, 15.0, widgets::GOLD, max);
        let builder = egui::UiBuilder::new().max_rect(place).id_salt("salvar");
        if widgets::button(&mut ui.new_child(builder), "SALVAR", size.x, Tone::Blue).clicked() {
            match self.downloads.save(&form.pending, &form.name, form.cover.as_deref()) {
                Ok(()) => {
                    self.form = None;
                    self.link.clear();
                }
                Err(e) => form.error = e,
            }
        }
    }

    fn settings(&self, ui: &mut Ui, s: &Snapshot) {
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::heading(ui, "SOM");
        option_row(ui, "Ordem das músicas", "", |ui| {
            let selected = usize::from(!s.library.shuffle);
            let options = ["Aleatória", "Sequencial"];
            if let Some(i) = widgets::dropdown(ui, &options, selected, "Ordem") {
                self.send(Cmd::SetShuffle(i == 0));
            }
        });
        let hint = match (s.found.is_empty(), s.library.shuffle) {
            (true, _) => "Não encontrei a pasta do jogo",
            (_, true) if !s.library.songs.is_empty() => "Entram só na ordem sequencial",
            _ if s.library.songs.is_empty() => "Tocam enquanto a sua lista está vazia",
            _ => "Tocam depois da sua última música",
        };
        option_row(ui, "Músicas do Rocket League", hint, |ui| {
            let on = s.library.game_songs;
            if widgets::checkbox(ui, on, "Músicas do Rocket League").clicked() {
                self.send(Cmd::SetGameSongs(!on));
            }
        });
        option_row(ui, "Normalizar volume", "Iguala a altura das músicas", |ui| {
            let on = s.library.normalize;
            if widgets::checkbox(ui, on, "Normalizar volume").clicked() {
                self.send(Cmd::SetNormalize(!on));
            }
        });
        ui.add_space(14.0);
        widgets::heading(ui, "CONEXÃO");
        let game = if s.game_running { "Aberto" } else { "Fechado" };
        option_row(ui, "Rocket League", "A música começa ao abrir", |ui| {
            widgets::status(ui, s.game_running, game);
        });
        let api = match (s.api_connected, s.game_running) {
            (true, _) => "Conectada",
            (false, true) => "Sem conexão: reinicie o jogo",
            (false, false) => "Esperando o jogo",
        };
        option_row(ui, "Stats API", "Avisa o app dos seus gols", |ui| {
            widgets::status(ui, s.api_connected, api);
        });
        let pad = if s.controller { "Encontrado" } else { "Não encontrado" };
        option_row(ui, "Controle", "R3 pula a música", |ui| {
            widgets::status(ui, s.controller, pad);
        });
    }

    /// O menu, com a situação de cada página.
    fn items(&self, s: &Snapshot) -> [Item; 4] {
        let songs = match s.library.songs.len() {
            0 if !s.game_songs().is_empty() => "SÓ AS DO JOGO".to_owned(),
            0 => "LISTA VAZIA".to_owned(),
            n => format!("{n} NA LISTA"),
        };
        let goal = match s.library.goal_songs.len() {
            0 => "NENHUMA MARCADA".to_owned(),
            1 => "1 MARCADA".to_owned(),
            n => format!("{n} MARCADAS"),
        };
        let (download, waiting) = match &*self.downloads.stage.lock().unwrap() {
            _ if self.form.is_some() => ("FALTAM DADOS".to_owned(), true),
            Stage::Review(_) => ("FALTAM DADOS".to_owned(), true),
            Stage::Working(_, Some(done)) => (format!("BAIXANDO {:.0}%", done * 100.0), true),
            Stage::Working(..) => ("BAIXANDO".to_owned(), true),
            _ => ("PELO LINK DO VÍDEO".to_owned(), false),
        };
        let trouble = s.game_running && !s.api_connected;
        let details = [
            (songs, false),
            (goal, false),
            (download, waiting),
            ("SOM E CONEXÃO".to_owned(), trouble),
        ];
        let mut details = details.into_iter();
        PAGES.map(|label| {
            let (detail, mark) = details.next().unwrap_or_default();
            Item { label, detail, mark }
        })
    }

    /// Faixa de baixo: o que está tocando, volume, pular e o medidor de boost.
    fn deck(&mut self, ui: &mut Ui, all: Rect, s: &Snapshot, live: bool) {
        const VOLUME: f32 = 104.0;
        const SKIP: f32 = 98.0;
        let boost = boost_center(all);
        let bar = Rect::from_min_max(
            pos2(all.left() - 30.0, all.bottom() - DECK),
            pos2(boost.x + 20.0, all.bottom() - 16.0),
        );
        widgets::ink_plate(ui.painter(), bar, 0.82);
        let y = bar.center().y;

        let path = s.now_playing();
        let track = path.as_ref().map(|path| self.track(s, path));
        let side = bar.height() - 16.0;
        let art = Rect::from_min_size(
            pos2(all.left() + widgets::MARGIN - 4.0, bar.top() + 8.0),
            vec2(side * 1.18, side),
        );
        let image = track.as_ref().and_then(|t| t.cover.as_ref());
        widgets::cover(ui.painter(), art, image, true);

        let skip = boost.x - widgets::BOOST_RADIUS - 12.0 - SKIP;
        let volume = skip - 66.0 - VOLUME;
        let left = art.right() + 14.0;
        let max = volume - 34.0 - left;
        let (title, below, color) = match &track {
            Some(t) if s.goal_playing => (t.title.as_str(), "Música de gol", widgets::ORANGE),
            Some(t) => (t.title.as_str(), t.artist.as_str(), widgets::LABEL),
            None if s.library.songs.is_empty() && s.game_songs().is_empty() => ("Nada tocando", "", widgets::LABEL),
            None => ("Nada tocando", "Clique no medidor", widgets::LABEL),
        };
        let align = Align2::LEFT_CENTER;
        let lift = if below.is_empty() { 0.0 } else { 10.0 };
        let at = pos2(left, y - lift);
        widgets::text(ui.painter(), at, align, title, 19.0, Color32::WHITE, max);
        let at = pos2(left, y + 13.0);
        widgets::text(ui.painter(), at, align, below, 14.0, color, max);

        let mut level = s.library.volume;
        widgets::speaker(ui.painter(), pos2(volume - 16.0, y), widgets::BLUE_TEXT);
        let place = Rect::from_min_size(pos2(volume, y - 13.0), vec2(VOLUME, 26.0));
        let builder = egui::UiBuilder::new().max_rect(place).id_salt("volume");
        if widgets::volume(&mut ui.new_child(builder), &mut level, VOLUME).changed() {
            self.send(Cmd::SetVolume(level));
        }
        let percent = format!("{:.0}%", level * 100.0);
        widgets::number(ui.painter(), pos2(skip - 14.0, y), &percent);

        let size = vec2(SKIP, widgets::BUTTON_HEIGHT);
        let place = Rect::from_min_size(pos2(skip, y - size.y / 2.0), size);
        let builder = egui::UiBuilder::new().max_rect(place).id_salt("pular");
        if widgets::button(&mut ui.new_child(builder), "PULAR", SKIP, Tone::Blue).clicked() {
            self.send(Cmd::Next);
        }

        let state = Boost {
            fuel: s.length.map(|_| self.flame.fuel),
            playing: s.playing || s.goal_playing,
            sparks: live,
            level: self.flame.level,
            burn: self.flame.burn,
            left: s.length.map(|l| clock(l.saturating_sub(s.position))).unwrap_or_default(),
        };
        if widgets::boost(ui, boost, &state).clicked() {
            self.send(Cmd::TogglePause);
        }
    }
}

fn boost_center(all: Rect) -> egui::Pos2 {
    all.right_bottom() - vec2(widgets::BOOST_RADIUS + 20.0, widgets::BOOST_RADIUS + 12.0)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested())
            && self.window.tray_available.load(Ordering::Relaxed)
            && !self.window.quitting.load(Ordering::Relaxed)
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
        self.tracks.keep(&s.library.songs);
        let ctx = ui.ctx().clone();
        let all = ui.max_rect();
        let opened = self.opened.get_or_insert_with(Instant::now).elapsed().as_secs_f32();

        // No gol, a janela inteira passa para o lado laranja.
        let goal = ctx.animate_bool_with_time(egui::Id::unique("gol"), s.goal_playing, widgets::secs(0.35));
        if s.goal_playing && self.scored.is_none() {
            self.scored = Some(Instant::now());
        } else if !s.goal_playing {
            self.scored = None;
        }
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let live = focused && widgets::secs(1.0) > 0.0 && (s.playing || s.goal_playing);
        if self.flame.follow(&s, live) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        widgets::backdrop(ui.painter(), all, goal, boost_center(all), self.flame.level.kick);
        let floor = all.bottom() - DECK;
        widgets::equalizer(ui.painter(), all, floor, &self.flame.spectrum.bars, goal);
        if let Some(scored) = self.scored {
            let age = scored.elapsed().as_secs_f32();
            widgets::burst(ui.painter(), boost_center(all), all.width(), age);
            if age < 1.0 {
                ctx.request_repaint();
            }
        }

        let turn = eased(self.turned, 0.22);
        let left = all.left() + MENU + 34.0;
        let name_at = pos2(left + 60.0 * (1.0 - turn), all.top() + 60.0);
        // Numa janela estreita, encolhe para não chegar no botão da direita.
        let height = 54.0 * ((all.right() - left - 200.0) / 310.0).clamp(0.6, 1.0);
        widgets::page_name(ui.painter(), name_at, all, PAGES[self.page], goal, height);

        let content = Rect::from_min_max(
            pos2(left, all.top() + 106.0),
            pos2(all.right() - 24.0, all.bottom() - 128.0),
        );
        let place = content.translate(vec2(24.0 * (1.0 - turn), 0.0));
        let builder = egui::UiBuilder::new().max_rect(place).id_salt(self.page);
        ui.scope_builder(builder, |ui| {
            ui.set_opacity(turn);
            match self.page {
                SONGS => self.songs(ui, &s),
                GOAL => self.goal(ui, &s),
                DOWNLOAD => self.download(ui),
                _ => {
                    let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                    scroll.show(ui, |ui| self.settings(ui, &s));
                }
            }
        });

        let column = Rect::from_min_max(
            pos2(all.left(), all.top() + 116.0),
            pos2(all.left() + MENU, content.bottom()),
        );
        let items = self.items(&s);
        let page = widgets::menu(ui, column, &items, self.page, opened);
        self.turn_to(page);
        if !s.error.is_empty() {
            let place = column.with_min_x(column.left() + widgets::MARGIN);
            let place = place.with_min_y(place.bottom() - 74.0);
            let builder = egui::UiBuilder::new().max_rect(place).id_salt("erro");
            ui.scope_builder(builder, |ui| {
                let text = egui::RichText::new(&s.error).size(13.0).color(widgets::GOLD);
                ui.add(egui::Label::new(text).wrap()).on_hover_text(&s.error);
            });
        }

        self.deck(ui, all, &s, live);
        widgets::wordmark(ui.painter(), pos2(all.left() + widgets::MARGIN - 2.0, all.top() + 24.0), goal);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            widgets::drop_here(ui.painter(), all);
        }
        if turn < 1.0 || opened < 1.0 {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_drains_with_the_song_and_refills_quickly_on_the_next() {
        let mut fuel = 0.4;
        for frame in 1..=100 {
            let left = 0.4 - frame as f32 * 0.001;
            fuel = refill(fuel, left, 0.016);
            assert_eq!(fuel, left);
        }
        // A próxima começa cheia: sobe em alguns quadros, sem passar do limite.
        let mut frames = 0;
        while fuel < 1.0 {
            let before = fuel;
            fuel = refill(fuel, 1.0, 0.016);
            assert!(fuel > before && fuel <= 1.0);
            frames += 1;
        }
        assert!((10..25).contains(&frames), "{frames}");
    }

    #[test]
    fn playhead_moves_smoothly_while_the_position_jumps() {
        // Posição em saltos de 50 ms, quadros de 16 ms.
        let (mut playhead, mut worst) = (0.0f32, 0.0f32);
        for frame in 1..600 {
            let time = frame as f32 * 0.016;
            let before = playhead;
            playhead = follow(playhead, (time / 0.05).floor() * 0.05, 0.016);
            assert!(playhead > before && playhead - before < 0.022);
            if frame > 100 {
                worst = worst.max((playhead - (time - 0.025)).abs());
            }
        }
        assert!(worst < 0.02, "{worst}");
        // Outra música: vai direto para o lugar.
        assert_eq!(follow(playhead, 0.0, 0.016), 0.0);
    }
}
