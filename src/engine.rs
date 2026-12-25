//! Toca as músicas numa thread própria, para continuar com a janela escondida.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use rand::seq::{IndexedRandom, SliceRandom};
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

use crate::{
    beat::{Beat, Listen},
    library::{self, Library},
    loudness::{self, Loudness},
};

/// Quanto tempo antes do fim a música começa a baixar.
const FADE: f32 = 3.0;
/// Passagem curta entre a música e a música de gol.
const GOAL_FADE: f32 = 0.4;
/// Depois do gol, a música que tocava continua por este tempo.
const GOAL_DELAY: Duration = Duration::from_secs(3);

pub enum Cmd {
    Add(Vec<PathBuf>),
    /// Música que já está na pasta do app.
    Added(PathBuf),
    Remove(usize),
    Play(usize),
    TogglePause,
    Next,
    SetShuffle(bool),
    SetVolume(f32),
    SetNormalize(bool),
    /// Resposta da medição de volume.
    Measured(PathBuf, Loudness),
    SetPlayerName(String),
    /// Nome encontrado automaticamente; só vale com o campo vazio.
    DetectedName(String),
    ToggleGoalSong(usize),
    TestGoal,
    // Vindos do jogo e do controle:
    GameRunning(bool),
    R3,
    Goal(String),
    GoalOver,
    ApiConnected(bool),
    InMatch(bool),
    ControllerFound(bool),
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub library: Library,
    pub current: Option<usize>,
    pub playing: bool,
    pub goal_playing: bool,
    pub game_running: bool,
    pub api_connected: bool,
    pub controller: bool,
    pub last_scorer: String,
    pub detected_name: String,
    pub error: String,
    pub in_match: bool,
    /// Menu de pausa aberto na partida (quem vê isso é o aviso sobre o jogo).
    pub paused: bool,
    /// Muda quando uma música começa ou volta a tocar, menos no gol.
    pub started: u64,
    /// Onde está a música que sai nos alto-falantes, e a duração dela, se o arquivo disser.
    pub position: Duration,
    pub length: Option<Duration>,
    /// A batida dessa música.
    pub beat: Arc<Beat>,
    goal_song: Option<PathBuf>,
}

impl Snapshot {
    /// O nome digitado; com o campo vazio, o encontrado.
    pub fn player_name(&self) -> &str {
        match self.library.player_name.trim() {
            "" => self.detected_name.trim(),
            typed => typed,
        }
    }

    /// A música que está saindo nos alto-falantes.
    pub fn now_playing(&self) -> Option<PathBuf> {
        if self.goal_playing {
            self.goal_song.clone()
        } else {
            self.current.and_then(|i| self.library.songs.get(i).cloned())
        }
    }
}

pub type Shared = Arc<Mutex<Snapshot>>;

pub fn start() -> (mpsc::Sender<Cmd>, Shared) {
    let (tx, rx) = mpsc::channel();
    let shared = Shared::default();
    shared.lock().unwrap().library = Library::load();
    let state = shared.clone();
    let measure = loudness::worker(tx.clone(), Cmd::Measured);
    thread::spawn(move || run(rx, state, measure));
    (tx, shared)
}

/// Coloca a música no player e devolve a duração dela, se o arquivo disser, e a batida.
fn append(player: &Player, path: &Path) -> Result<(Option<Duration>, Arc<Beat>), String> {
    let fail = |e: String| format!("Não consegui tocar {}: {e}", library::title(path));
    let file = File::open(path).map_err(|e| fail(e.to_string()))?;
    let source = Decoder::try_from(file).map_err(|e| fail(e.to_string()))?;
    let length = source.total_duration();
    let (source, beat) = Listen::new(source);
    player.append(source);
    player.play();
    Ok((length, beat))
}

/// Fração do volume conforme o que falta para a música acabar.
fn fade_gain(position: Duration, length: Option<Duration>) -> f32 {
    let Some(length) = length else {
        return 1.0;
    };
    (length.saturating_sub(position).as_secs_f32() / FADE).min(1.0)
}

struct Engine {
    music: Player,
    goal: Player,
    music_length: Option<Duration>,
    goal_length: Option<Duration>,
    music_beat: Arc<Beat>,
    goal_beat: Arc<Beat>,
    /// Ordem de reprodução (índices da lista) e posição atual nela.
    order: Vec<usize>,
    pos: usize,
    playing: bool,
    /// A música de gol está no ar (ainda não começou a sair).
    goal_on: bool,
    /// Quando a música do último gol deve entrar.
    goal_at: Option<Instant>,
    /// Posição do fade entre as duas, de 0 a 1.
    music_env: f32,
    goal_env: f32,
}

/// Anda na direção do alvo, no máximo `step`.
fn approach(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

/// Ajuste da normalização para uma música.
fn normalized(s: &Snapshot, path: Option<&PathBuf>, target: f64) -> f32 {
    path.filter(|_| s.library.normalize)
        .and_then(|p| s.library.loudness.get(p))
        .map_or(1.0, |&l| loudness::gain(l, target))
}

impl Engine {
    /// Corta a música de gol na hora, sem fade.
    fn stop_goal(&mut self) {
        self.goal.clear();
        self.goal_on = false;
        self.goal_at = None;
        self.goal_env = 0.0;
        self.music_env = 1.0;
    }

    fn rebuild_order(&mut self, s: &Snapshot) {
        self.order = (0..s.library.songs.len()).collect();
        if s.library.shuffle {
            self.order.shuffle(&mut rand::rng());
        }
        // Mantém a música atual como ponto de partida.
        self.pos = match s.current.and_then(|c| self.order.iter().position(|&i| i == c)) {
            Some(p) if s.library.shuffle => {
                self.order.swap(0, p);
                0
            }
            Some(p) => p,
            None => 0,
        };
    }

    /// Começa a música na posição atual, pulando arquivos que não abrem.
    fn start_current(&mut self, s: &mut Snapshot) {
        self.music.clear();
        s.current = None;
        for _ in 0..self.order.len() {
            let index = self.order[self.pos];
            match append(&self.music, &s.library.songs[index]) {
                Ok((length, beat)) => {
                    (self.music_length, self.music_beat) = (length, beat);
                    s.current = Some(index);
                    s.started += 1;
                    self.playing = true;
                    return;
                }
                Err(e) => s.error = e,
            }
            self.pos = (self.pos + 1) % self.order.len();
        }
        self.playing = false;
    }

    fn next(&mut self, s: &mut Snapshot) {
        if self.order.is_empty() {
            return;
        }
        if s.current.is_some() {
            self.pos += 1;
            if self.pos >= self.order.len() {
                self.pos = 0;
                if s.library.shuffle {
                    let last = s.current;
                    self.order.shuffle(&mut rand::rng());
                    // Evita repetir a mesma música na virada.
                    if self.order.len() > 1 && Some(self.order[0]) == last {
                        self.order.swap(0, 1);
                    }
                }
            }
        }
        self.start_current(s);
    }

    fn set_playing(&mut self, play: bool, s: &mut Snapshot) {
        if !play {
            self.music.pause();
            self.stop_goal();
            self.playing = false;
        } else if s.current.is_none() {
            self.next(s);
        } else {
            self.music.play();
            self.playing = true;
            s.started += 1;
        }
    }

    fn play_goal(&mut self, s: &mut Snapshot) {
        // Com várias marcadas, sorteia uma a cada gol.
        let Some(path) = s.library.goal_songs.choose(&mut rand::rng()).cloned() else {
            return;
        };
        self.goal.clear();
        match append(&self.goal, &path) {
            Ok((length, beat)) => {
                (self.goal_length, self.goal_beat) = (length, beat);
                self.goal_on = true;
                self.goal_env = 0.0;
                self.goal.set_volume(0.0);
                s.goal_song = Some(path);
                s.goal_playing = true;
            }
            Err(e) => s.error = e,
        }
    }
}

fn run(rx: mpsc::Receiver<Cmd>, shared: Shared, measure: mpsc::Sender<PathBuf>) {
    let sink = match DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => sink,
        Err(e) => {
            shared.lock().unwrap().error = format!("Sem saída de áudio: {e}");
            return;
        }
    };
    let mut engine = Engine {
        music: Player::connect_new(sink.mixer()),
        goal: Player::connect_new(sink.mixer()),
        music_length: None,
        goal_length: None,
        music_beat: Arc::default(),
        goal_beat: Arc::default(),
        order: Vec::new(),
        pos: 0,
        playing: false,
        goal_on: false,
        goal_at: None,
        music_env: 1.0,
        goal_env: 0.0,
    };
    {
        let s = shared.lock().unwrap();
        engine.rebuild_order(&s);
        for song in &s.library.songs {
            if !s.library.loudness.contains_key(song) {
                let _ = measure.send(song.clone());
            }
        }
    }
    let mut tick = Instant::now();

    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(cmd) => Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let mut s = shared.lock().unwrap();
        let mut save = false;
        match cmd {
            Some(Cmd::Add(paths)) => {
                for path in paths.iter().filter(|p| library::is_mp3(p)) {
                    match library::import(path, "musicas") {
                        Ok(copy) => {
                            let _ = measure.send(copy.clone());
                            s.library.songs.push(copy);
                        }
                        Err(e) => s.error = format!("Não consegui adicionar: {e}"),
                    }
                }
                engine.rebuild_order(&s);
                save = true;
            }
            Some(Cmd::Added(song)) => {
                let _ = measure.send(song.clone());
                s.library.songs.push(song);
                engine.rebuild_order(&s);
                save = true;
            }
            Some(Cmd::Remove(index)) if index < s.library.songs.len() => {
                let path = s.library.songs.remove(index);
                s.library.goal_songs.retain(|p| *p != path);
                s.library.loudness.remove(&path);
                // Apaga só a cópia do app; o arquivo original fica onde está.
                if path.starts_with(library::data_dir()) {
                    let _ = std::fs::remove_file(path);
                }
                let removed_current = s.current == Some(index);
                s.current = match s.current {
                    Some(c) if c == index => None,
                    Some(c) if c > index => Some(c - 1),
                    other => other,
                };
                engine.rebuild_order(&s);
                if removed_current {
                    engine.music.clear();
                    if engine.playing {
                        engine.next(&mut s);
                    }
                }
                save = true;
            }
            Some(Cmd::Play(index)) => {
                if let Some(p) = engine.order.iter().position(|&i| i == index) {
                    engine.stop_goal();
                    engine.pos = p;
                    engine.start_current(&mut s);
                }
            }
            Some(Cmd::TogglePause) => {
                let play = !engine.playing;
                engine.set_playing(play, &mut s);
            }
            Some(Cmd::Next) => {
                engine.stop_goal();
                engine.next(&mut s);
            }
            // Na partida, só com o menu de pausa aberto, como no jogo original.
            Some(Cmd::R3) if s.game_running && (!s.in_match || s.paused) => {
                // Durante a música de gol, R3 pula só ela e o álbum volta.
                if engine.goal_on {
                    engine.goal_on = false;
                    s.started += 1;
                } else {
                    engine.next(&mut s);
                }
            }
            Some(Cmd::Goal(scorer)) => {
                s.last_scorer = scorer.clone();
                let me = s.player_name().to_lowercase();
                if !me.is_empty() && scorer.trim().to_lowercase() == me {
                    engine.goal_at = Some(Instant::now() + GOAL_DELAY);
                }
            }
            Some(Cmd::TestGoal) => engine.play_goal(&mut s),
            Some(Cmd::GameRunning(running)) if running != s.game_running => {
                s.game_running = running;
                engine.set_playing(running, &mut s);
            }
            Some(Cmd::SetShuffle(on)) => {
                s.library.shuffle = on;
                engine.rebuild_order(&s);
                save = true;
            }
            Some(Cmd::SetVolume(v)) => {
                s.library.volume = v;
                save = true;
            }
            Some(Cmd::DetectedName(name)) => s.detected_name = name,
            Some(Cmd::SetPlayerName(name)) => {
                s.library.player_name = name;
                save = true;
            }
            Some(Cmd::GoalOver) => {
                engine.goal_on = false;
                engine.goal_at = None;
            }
            Some(Cmd::SetNormalize(on)) => {
                s.library.normalize = on;
                save = true;
            }
            Some(Cmd::Measured(path, loudness)) if s.library.songs.contains(&path) => {
                s.library.loudness.insert(path, loudness);
                save = true;
            }
            Some(Cmd::ToggleGoalSong(index)) => {
                if let Some(path) = s.library.songs.get(index).cloned() {
                    s.library.toggle_goal(path);
                    save = true;
                }
            }
            Some(Cmd::ApiConnected(on)) => s.api_connected = on,
            Some(Cmd::ControllerFound(on)) => s.controller = on,
            Some(Cmd::InMatch(on)) => s.in_match = on,
            _ => {}
        }

        if engine.goal_at.is_some_and(|at| Instant::now() >= at) {
            engine.goal_at = None;
            engine.play_goal(&mut s);
        }

        // A música de gol terminou sozinha.
        if engine.goal.empty() {
            engine.goal_on = false;
        }
        // Passagem curta: uma sai enquanto a outra entra.
        let step = tick.elapsed().as_secs_f32() / GOAL_FADE;
        tick = Instant::now();
        let goal_on = engine.goal_on;
        engine.goal_env = approach(engine.goal_env, f32::from(u8::from(goal_on)), step);
        engine.music_env = approach(engine.music_env, f32::from(u8::from(!goal_on)), step);
        if !goal_on && engine.goal_env == 0.0 && !engine.goal.empty() {
            engine.goal.clear();
        }
        // O álbum pausa depois de sair e volta de onde parou.
        if goal_on && engine.music_env == 0.0 {
            engine.music.pause();
        } else if !goal_on && engine.playing && engine.music.is_paused() {
            engine.music.play();
        }

        // Música terminou: passa para a próxima.
        if engine.playing && !goal_on && engine.music.empty() {
            engine.next(&mut s);
        }

        // Volume escolhido, com a normalização e os fades.
        let volume = s.library.volume;
        let song = s.current.and_then(|i| s.library.songs.get(i));
        let gain = fade_gain(engine.music.get_pos(), engine.music_length)
            * normalized(&s, song, loudness::MUSIC_TARGET)
            * engine.music_env;
        engine.music.set_volume(volume * gain);
        let gain = fade_gain(engine.goal.get_pos(), engine.goal_length)
            * normalized(&s, s.goal_song.as_ref(), loudness::GOAL_TARGET)
            * engine.goal_env;
        engine.goal.set_volume(volume * gain);

        s.playing = engine.playing;
        s.goal_playing = goal_on;
        (s.position, s.length) = match (goal_on, s.current) {
            (true, _) => (engine.goal.get_pos(), engine.goal_length),
            (false, Some(_)) => (engine.music.get_pos(), engine.music_length),
            (false, None) => (Duration::ZERO, None),
        };
        s.beat = if goal_on { &engine.goal_beat } else { &engine.music_beat }.clone();
        if save && let Err(e) = s.library.save() {
            s.error = format!("Não consegui salvar: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toca de verdade (volume da biblioteca de teste):
    /// `XDG_DATA_HOME=... cargo test atraso_do_gol -- --ignored`
    #[test]
    #[ignore]
    fn atraso_do_gol() {
        let (tx, shared) = start();
        let wait = |ms| thread::sleep(Duration::from_millis(ms));
        let goal = || shared.lock().unwrap().goal_playing;
        let score = || tx.send(Cmd::Goal("Teste".into())).unwrap();
        tx.send(Cmd::DetectedName("Teste".into())).unwrap();
        tx.send(Cmd::Play(0)).unwrap();
        wait(500);
        score();
        wait(2700);
        assert!(!goal(), "entrou antes dos 3 segundos");
        wait(600);
        assert!(goal(), "não entrou depois dos 3 segundos");
        tx.send(Cmd::GoalOver).unwrap();
        wait(800);
        assert!(!goal(), "não saiu no fim do replay");
        score();
        wait(1000);
        tx.send(Cmd::GoalOver).unwrap();
        wait(2800);
        assert!(!goal(), "entrou depois do replay já pulado");
    }

    #[test]
    fn goal_fade_moves_in_small_steps_and_stops_at_the_target() {
        assert_eq!(approach(0.0, 1.0, 0.25), 0.25);
        assert_eq!(approach(0.9, 1.0, 0.25), 1.0);
        assert_eq!(approach(0.1, 0.0, 0.25), 0.0);
    }

    #[test]
    fn fades_only_in_the_last_three_seconds() {
        let secs = Duration::from_secs_f32;
        let length = Some(secs(60.0));
        assert_eq!(fade_gain(secs(10.0), length), 1.0);
        assert_eq!(fade_gain(secs(57.0), length), 1.0);
        assert_eq!(fade_gain(secs(58.5), length), 0.5);
        assert_eq!(fade_gain(secs(61.0), length), 0.0);
        assert_eq!(fade_gain(secs(10.0), None), 1.0);
    }

    /// Mostra a duração que o decodificador enxerga nas músicas do app.
    #[test]
    #[ignore]
    fn duracoes() {
        for song in Library::load().songs {
            let source = Decoder::try_from(File::open(&song).unwrap()).unwrap();
            println!("{:?} {}", source.total_duration(), library::title(&song));
        }
    }
}
