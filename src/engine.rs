//! Toca as músicas numa thread própria, para continuar com a janela escondida.

use std::{
    io::Write,
    collections::HashSet,
    num::NonZero,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rand::seq::IndexedRandom;
use rodio::{ChannelCount, DeviceSinkBuilder, Player, SampleRate, Source, source::UniformSourceIterator};

use crate::{
    beat::{Beat, Listen},
    game_songs::{self, GameSong},
    library::{self, Library},
    loudness::{self, Loudness},
    shuffle,
};

/// Quanto tempo antes do fim a música começa a baixar.
const FADE: f32 = 3.0;
/// Passagem curta entre a música e a música de gol.
const GOAL_FADE: f32 = 0.4;
/// Todas as músicas saem com dois canais.
const STEREO: ChannelCount = NonZero::new(2).unwrap();
/// Depois do gol, a música que tocava continua por este tempo.
const GOAL_DELAY: Duration = Duration::from_secs(3);

pub enum Cmd {
    Add(Vec<PathBuf>),
    /// Música que já está na pasta do app.
    Added(PathBuf),
    Remove(usize),
    Play(PathBuf),
    TogglePause,
    Next,
    SetShuffle(bool),
    SetVolume(f32),
    SetNormalize(bool),
    SetGameSongs(bool),
    /// As músicas encontradas na pasta do jogo.
    GameSongs(Vec<GameSong>),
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
    /// Todas as do jogo, mesmo desligadas nos ajustes.
    pub found: Arc<Vec<GameSong>>,
    pub current: Option<PathBuf>,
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

    /// As músicas do jogo que podem tocar.
    pub fn game_songs(&self) -> &[GameSong] {
        if self.library.game_songs { &self.found } else { &[] }
    }

    pub fn game_song(&self, path: &Path) -> Option<&GameSong> {
        self.found.iter().find(|song| song.path == path)
    }

    /// A música que está saindo nos alto-falantes.
    pub fn now_playing(&self) -> Option<PathBuf> {
        if self.goal_playing {
            self.goal_song.clone()
        } else {
            self.current.clone()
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
    // São milhares de arquivos na pasta do jogo: a janela não espera.
    let found = tx.clone();
    thread::spawn(move || found.send(Cmd::GameSongs(game_songs::find())));
    (tx, shared)
}

/// Se o R3 vale agora. Cada aperto fica em `r3.log`, para saber por que não pulou.
fn note_r3(s: &Snapshot) -> bool {
    let skips = s.game_running && (!s.in_match || s.paused);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(library::data_dir().join("r3.log"));
    if let Ok(mut file) = file {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let _ = writeln!(
            file,
            "{time} jogo={} partida={} pausa={} pulou={skips}",
            s.game_running, s.in_match, s.paused
        );
    }
    skips
}

/// Coloca a música no player e devolve a duração dela, se o arquivo disser, e a batida.
fn append(
    player: &Player,
    path: &Path,
    rate: SampleRate,
) -> Result<(Option<Duration>, Arc<Beat>), String> {
    let fail = |e: String| format!("Não consegui tocar {}: {e}", library::title(path));
    let source = library::open(path).map_err(fail)?;
    let length = source.total_duration();
    Ok((length, play(player, source, rate)))
}

/// Toca já na taxa da saída de áudio. O rodio não percebe a mudança de taxa entre
/// uma música do jogo (44,1 kHz) e um MP3 de 48 kHz, e a segunda sairia fora do tom.
fn play(player: &Player, source: impl Source + Send + 'static, rate: SampleRate) -> Arc<Beat> {
    let (source, beat) = Listen::new(source);
    player.append(UniformSourceIterator::new(source, STEREO, rate));
    player.play();
    beat
}

/// Fração do volume conforme o que falta para a música acabar.
fn fade_gain(position: Duration, length: Option<Duration>) -> f32 {
    let Some(length) = length else {
        return 1.0;
    };
    (length.saturating_sub(position).as_secs_f32() / FADE).min(1.0)
}

struct Engine {
    /// Taxa da saída de áudio.
    rate: SampleRate,
    music: Player,
    goal: Player,
    music_length: Option<Duration>,
    goal_length: Option<Duration>,
    music_beat: Arc<Beat>,
    goal_beat: Arc<Beat>,
    /// As músicas que podem tocar, na ordem da lista, e a posição atual.
    order: Vec<PathBuf>,
    pos: usize,
    playing: bool,
    /// Quem mede o volume, e as músicas do jogo já pedidas.
    measure: mpsc::Sender<PathBuf>,
    asked: HashSet<PathBuf>,
    /// O histórico mudou e precisa ser salvo.
    heard: bool,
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
        .and_then(|p| {
            let measured = s.library.loudness.get(p).copied();
            measured.or_else(|| s.game_song(p).map(|_| loudness::TYPICAL))
        })
        .map_or(1.0, |l| loudness::gain(l, target))
}

impl Engine {
    fn new(
        music: Player,
        goal: Player,
        rate: SampleRate,
        measure: mpsc::Sender<PathBuf>,
    ) -> Self {
        Self {
            rate,
            music,
            goal,
            music_length: None,
            goal_length: None,
            music_beat: Arc::default(),
            goal_beat: Arc::default(),
            order: Vec::new(),
            pos: 0,
            playing: false,
            measure,
            asked: HashSet::new(),
            heard: false,
            goal_on: false,
            goal_at: None,
            music_env: 1.0,
            goal_env: 0.0,
        }
    }

    /// Corta a música de gol na hora, sem fade.
    fn stop_goal(&mut self) {
        self.goal.clear();
        self.goal_on = false;
        self.goal_at = None;
        self.goal_env = 0.0;
        self.music_env = 1.0;
    }

    fn rebuild_order(&mut self, s: &Snapshot) {
        self.order = s.library.songs.clone();
        // As do jogo vêm depois da última. Na ordem aleatória seriam a maioria,
        // então só entram quando a lista está vazia.
        if !s.library.shuffle || self.order.is_empty() {
            self.order.extend(s.game_songs().iter().map(|song| song.path.clone()));
        }
        // Mantém a música atual como ponto de partida.
        let current = s.current.as_ref();
        self.pos = self.order.iter().position(|p| Some(p) == current).unwrap_or(0);
    }

    /// Começa esta música. `false` se o arquivo não abre.
    fn start(&mut self, path: PathBuf, s: &mut Snapshot) -> bool {
        self.music.clear();
        s.current = None;
        // As que não abrem também contam, para não serem sorteadas sempre.
        s.library.history.played(&path);
        self.heard = true;
        match append(&self.music, &path, self.rate) {
            Ok((length, beat)) => {
                (self.music_length, self.music_beat) = (length, beat);
                s.current = Some(path);
                s.started += 1;
                self.playing = true;
                self.measure_game_songs(s);
                true
            }
            Err(e) => {
                s.error = e;
                self.playing = false;
                false
            }
        }
    }

    /// São centenas de músicas do jogo: mede só a que toca e a seguinte.
    fn measure_game_songs(&mut self, s: &Snapshot) {
        let after = self.order.get(self.pos + 1);
        for path in s.current.iter().chain(after) {
            if s.game_song(path).is_some()
                && !s.library.loudness.contains_key(path)
                && self.asked.insert(path.clone())
            {
                let _ = self.measure.send(path.clone());
            }
        }
    }

    /// Começa a música na posição atual, pulando arquivos que não abrem.
    fn start_current(&mut self, s: &mut Snapshot) {
        for _ in 0..self.order.len() {
            if self.start(self.order[self.pos].clone(), s) {
                return;
            }
            self.pos = (self.pos + 1) % self.order.len();
        }
    }

    /// Toca a música escolhida na lista e segue a ordem a partir dela.
    fn play(&mut self, path: PathBuf, s: &mut Snapshot) {
        if let Some(p) = self.order.iter().position(|p| *p == path) {
            self.pos = p;
            self.start_current(s);
        } else {
            // Uma do jogo na ordem aleatória: toca só ela, e o sorteio continua depois.
            self.start(path, s);
        }
    }

    fn next(&mut self, s: &mut Snapshot) {
        if self.order.is_empty() {
            self.music.clear();
            s.current = None;
            self.playing = false;
            return;
        }
        if s.library.shuffle {
            let drawn = shuffle::draw(&self.order, &s.library.history, &mut rand::rng());
            self.pos = drawn.unwrap_or(0);
        } else if s.current.is_some() && s.current.as_ref() == self.order.get(self.pos) {
            self.pos = (self.pos + 1) % self.order.len();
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
        match append(&self.goal, &path, self.rate) {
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
    let (music, goal) = (Player::connect_new(sink.mixer()), Player::connect_new(sink.mixer()));
    let mut engine = Engine::new(music, goal, sink.config().sample_rate(), measure);
    {
        let s = shared.lock().unwrap();
        engine.rebuild_order(&s);
        for song in &s.library.songs {
            if !s.library.loudness.contains_key(song) {
                let _ = engine.measure.send(song.clone());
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
                            let _ = engine.measure.send(copy.clone());
                            s.library.songs.push(copy);
                        }
                        Err(e) => s.error = format!("Não consegui adicionar: {e}"),
                    }
                }
                engine.rebuild_order(&s);
                save = true;
            }
            Some(Cmd::Added(song)) => {
                let _ = engine.measure.send(song.clone());
                s.library.songs.push(song);
                engine.rebuild_order(&s);
                save = true;
            }
            Some(Cmd::Remove(index)) if index < s.library.songs.len() => {
                let path = s.library.songs.remove(index);
                s.library.goal_songs.retain(|p| *p != path);
                s.library.loudness.remove(&path);
                s.library.history.forget(&path);
                // Apaga só a cópia do app; o arquivo original fica onde está.
                if path.starts_with(library::data_dir()) {
                    let _ = std::fs::remove_file(&path);
                }
                let removed_current = s.current.as_ref() == Some(&path);
                if removed_current {
                    s.current = None;
                }
                engine.rebuild_order(&s);
                if removed_current {
                    engine.music.clear();
                    if engine.playing {
                        engine.next(&mut s);
                    }
                }
                save = true;
            }
            Some(Cmd::Play(path)) => {
                engine.stop_goal();
                engine.play(path, &mut s);
            }
            Some(Cmd::GameSongs(found)) => {
                s.found = Arc::new(found);
                engine.rebuild_order(&s);
                // O jogo já estava aberto e não havia outra música para começar.
                if s.game_running && s.current.is_none() && s.library.songs.is_empty() {
                    engine.next(&mut s);
                }
            }
            Some(Cmd::SetGameSongs(on)) => {
                s.library.game_songs = on;
                let stopped = !on && s.current.as_ref().is_some_and(|c| s.game_song(c).is_some());
                if stopped {
                    s.current = None;
                }
                engine.rebuild_order(&s);
                if stopped {
                    engine.music.clear();
                    if engine.playing {
                        engine.next(&mut s);
                    }
                }
                save = true;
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
            Some(Cmd::R3) if !note_r3(&s) => {}
            Some(Cmd::R3) => {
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
            Some(Cmd::Measured(path, loudness))
                if s.library.songs.contains(&path) || s.game_song(&path).is_some() =>
            {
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
        let gain = fade_gain(engine.music.get_pos(), engine.music_length)
            * normalized(&s, s.current.as_ref(), loudness::MUSIC_TARGET)
            * engine.music_env;
        engine.music.set_volume(volume * gain);
        let gain = fade_gain(engine.goal.get_pos(), engine.goal_length)
            * normalized(&s, s.goal_song.as_ref(), loudness::GOAL_TARGET)
            * engine.goal_env;
        engine.goal.set_volume(volume * gain);

        s.playing = engine.playing;
        s.goal_playing = goal_on;
        (s.position, s.length) = match (goal_on, &s.current) {
            (true, _) => (engine.goal.get_pos(), engine.goal_length),
            (false, Some(_)) => (engine.music.get_pos(), engine.music_length),
            (false, None) => (Duration::ZERO, None),
        };
        s.beat = if goal_on { &engine.goal_beat } else { &engine.music_beat }.clone();
        save |= std::mem::take(&mut engine.heard);
        if save && let Err(e) = s.library.save() {
            s.error = format!("Não consegui salvar: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: SampleRate = NonZero::new(48_000).unwrap();

    /// Meio segundo de um lá, sem avisar quanto falta, como as músicas do jogo.
    struct Tone {
        rate: u32,
        at: u32,
    }

    impl Iterator for Tone {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            self.at += 1;
            let time = self.at as f32 / self.rate as f32;
            (time < 0.5).then(|| (time * 440.0 * std::f32::consts::TAU).sin())
        }
    }

    impl Source for Tone {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> ChannelCount {
            NonZero::new(1).unwrap()
        }

        fn sample_rate(&self) -> SampleRate {
            NonZero::new(self.rate).unwrap()
        }

        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    /// A duração que sai nos alto-falantes, misturando as músicas do app e as do jogo:
    /// `cargo test --release velocidade -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn velocidade() {
        let own = Library::load().songs;
        let game = game_songs::find();
        let (player, output) = Player::new();
        let mut output = UniformSourceIterator::new(output, STEREO, HZ);
        for (own, game) in own.iter().zip(&game).take(4) {
            for path in [own, &game.path, own] {
                let (length, _) = append(&player, path, HZ).unwrap();
                let mut samples = 0u64;
                while !player.empty() {
                    output.next();
                    samples += 1;
                }
                let (heard, length) = (samples as f64 / 96_000.0, length.unwrap().as_secs_f64());
                println!("{heard:.2} s de {length:.2} s {}", library::title(path));
                assert!((heard - length).abs() < 0.1);
            }
        }
    }

    #[test]
    fn pitch_stays_right_when_the_sample_rate_changes_between_songs() {
        for rates in [[44_100, 48_000], [48_000, 44_100]] {
            let (player, output) = Player::new();
            for rate in rates {
                play(&player, Tone { rate, at: 0 }, HZ);
            }
            // O que a placa de áudio recebe: 1 canal, na taxa dela.
            let output = UniformSourceIterator::new(output, NonZero::new(1).unwrap(), HZ);
            let heard: Vec<f32> = output.take(48_000).collect();
            for (rate, half) in rates.iter().zip(heard.chunks(24_000)) {
                let middle = &half[4_000..20_000];
                let waves = middle.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
                let pitch = waves as f32 * 3.0;
                assert!((pitch - 440.0).abs() < 5.0, "{rate} Hz: {pitch} em {rates:?}");
            }
        }
    }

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
        let first = shared.lock().unwrap().library.songs[0].clone();
        tx.send(Cmd::Play(first)).unwrap();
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

    /// Um motor sem saída de áudio, com duas músicas da lista e duas do jogo.
    fn silent(name: &str, shuffle: bool) -> (Engine, Snapshot, Vec<PathBuf>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rocket-music-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut wav = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend([0x44, 0xac, 0, 0, 0x88, 0x58, 1, 0, 2, 0, 16, 0]);
        wav.extend(b"data\x08\0\0\0\0\0\0\0\0\0\0\0");
        let songs: Vec<PathBuf> = ["a", "b", "x", "y"].map(|n| dir.join(n)).into();
        for song in &songs {
            std::fs::write(song, &wav).unwrap();
        }
        let game = songs[2..].iter().map(|path| GameSong {
            path: path.clone(),
            title: String::new(),
            artist: String::new(),
            art: Default::default(),
        });
        let mut s = Snapshot { found: Arc::new(game.collect()), ..Default::default() };
        s.library.songs = songs[..2].to_vec();
        s.library.shuffle = shuffle;
        // Alguém precisa consumir o som, como faria a placa de áudio.
        let player = || {
            let (player, mut output) = Player::new();
            thread::spawn(move || while output.next().is_some() {});
            player
        };
        let mut engine = Engine::new(player(), player(), HZ, mpsc::channel().0);
        engine.rebuild_order(&s);
        (engine, s, songs, dir)
    }

    fn played(engine: &mut Engine, s: &mut Snapshot, times: usize) -> Vec<PathBuf> {
        let mut next = || {
            engine.next(s);
            s.current.clone().unwrap()
        };
        (0..times).map(|_| next()).collect()
    }

    #[test]
    fn game_songs_come_after_the_last_one_of_the_list() {
        let (mut engine, mut s, songs, dir) = silent("sequencia", false);
        assert_eq!(played(&mut engine, &mut s, 5), [&songs[..], &songs[..1]].concat());
        // Uma música nova na lista entra antes delas, sem mudar a que toca.
        engine.play(songs[2].clone(), &mut s);
        s.library.songs.push(songs[1].with_file_name("a"));
        engine.rebuild_order(&s);
        assert_eq!(s.current.as_ref(), Some(&songs[2]));
        assert_eq!(played(&mut engine, &mut s, 1), songs[3..]);
        // Desligadas, só a lista toca.
        s.library.songs.pop();
        s.library.game_songs = false;
        s.current = None;
        engine.rebuild_order(&s);
        assert_eq!(played(&mut engine, &mut s, 3), [&songs[..2], &songs[..1]].concat());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shuffle_leaves_game_songs_out_unless_the_list_is_empty() {
        let (mut engine, mut s, songs, dir) = silent("aleatoria", true);
        let own = |path: &PathBuf| songs[..2].contains(path);
        assert!(played(&mut engine, &mut s, 9).iter().all(own));
        // Escolhida à mão, toca uma e volta para a lista.
        engine.play(songs[3].clone(), &mut s);
        assert_eq!(s.current.as_ref(), Some(&songs[3]));
        assert!(played(&mut engine, &mut s, 1).iter().all(own));
        // Um arquivo que sumiu é pulado, sem prender o sorteio nele.
        std::fs::remove_file(&songs[0]).unwrap();
        assert!(played(&mut engine, &mut s, 6).iter().all(|p| *p == songs[1]));
        s.library.songs.clear();
        s.current = None;
        engine.rebuild_order(&s);
        assert!(!played(&mut engine, &mut s, 9).iter().any(own));
        // Sem nada para tocar, para.
        s.library.game_songs = false;
        engine.rebuild_order(&s);
        engine.next(&mut s);
        assert!(s.current.is_none() && !engine.playing);
        std::fs::remove_dir_all(dir).unwrap();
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
            let source = library::open(&song).unwrap();
            println!("{:?} {}", source.total_duration(), library::title(&song));
        }
    }
}
