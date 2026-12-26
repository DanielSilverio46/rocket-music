//! Tudo que vem de fora: o processo do jogo, a Stats API e o controle.

use std::{
    collections::HashSet,
    fs,
    io::Write,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
    time::Duration,
};

use evdev::{EventSummary, KeyCode};
use serde_json::Value;

use crate::{engine::Cmd, library, player};

const API_PORT: u16 = 49123;

pub fn start(tx: Sender<Cmd>) {
    enable_stats_api();
    let t = tx.clone();
    thread::spawn(move || watch_process(t));
    let t = tx.clone();
    thread::spawn(move || watch_api(t));
    thread::spawn(move || watch_controllers(tx));
}

pub fn read_json(path: PathBuf) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// Pastas onde o jogo pode estar instalado: Heroic e a padrão da Steam.
pub fn install_dirs() -> Vec<PathBuf> {
    let steam = dirs::data_dir().map(|d| d.join("Steam/steamapps/common/rocketleague"));
    heroic_dir().into_iter().chain(steam).collect()
}

fn heroic_dir() -> Option<PathBuf> {
    let file = dirs::config_dir()?.join("heroic/legendaryConfig/legendary/installed.json");
    // "Sugar" é o nome interno do Rocket League na Epic.
    read_json(file)?["Sugar"]["install_path"].as_str().map(PathBuf::from)
}

/// Arquivos de configuração da Stats API numa instalação do Heroic.
fn stats_api_files() -> Vec<PathBuf> {
    let Some(heroic) = dirs::config_dir().map(|d| d.join("heroic")) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    if let Some(dir) = heroic_dir() {
        files.push(dir.join("TAGame/Config/DefaultStatsAPI.ini"));
    }
    if let Some(prefix) = read_json(heroic.join("GamesConfig/Sugar.json"))
        .and_then(|v| v["Sugar"]["winePrefix"].as_str().map(PathBuf::from))
    {
        // O arquivo do usuário tem prioridade sobre o Default.
        files.push(prefix.join(
            "drive_c/users/steamuser/Documents/My Games/Rocket League/TAGame/Config/TAStatsAPI.ini",
        ));
    }
    files
}

/// Liga a API se uma atualização do jogo a tiver desligado, guardando uma cópia.
fn enable_stats_api() {
    for file in stats_api_files() {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if let Some(new) = enabled(&text) {
            let backup = file.with_extension("ini.bak");
            if (backup.exists() || fs::copy(&file, &backup).is_ok())
                && let Err(e) = fs::write(&file, new)
            {
                eprintln!("Não consegui ligar a Stats API em {}: {e}", file.display());
            }
        }
    }
}

/// Devolve o novo texto somente se a API estiver desligada.
fn enabled(text: &str) -> Option<String> {
    let off = |line: &str| line.trim() == "PacketSendRate=0";
    text.lines().any(off).then(|| {
        text.split_inclusive('\n')
            .map(|line| {
                if off(line) {
                    line.replacen("PacketSendRate=0", "PacketSendRate=30", 1)
                } else {
                    line.to_owned()
                }
            })
            .collect()
    })
}

fn game_is_running() -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|e| {
        fs::read(e.path().join("cmdline")).is_ok_and(|c| {
            String::from_utf8_lossy(&c)
                .to_ascii_lowercase()
                .contains("rocketleague.exe")
        })
    })
}

fn watch_process(tx: Sender<Cmd>) {
    let mut was_running = false;
    let mut checks = 0u32;
    loop {
        let running = game_is_running();
        if tx.send(Cmd::GameRunning(running)).is_err() {
            return;
        }
        // Ao abrir o app e o jogo, e de tempos em tempos enquanto se joga,
        // porque o registro novo leva um pouco para ser escrito.
        if checks == 0 || (running && (!was_running || checks % 10 == 0)) {
            if let Some(name) = player::detect() {
                let _ = tx.send(Cmd::DetectedName(name));
            }
        }
        was_running = running;
        checks = checks.wrapping_add(1);
        thread::sleep(Duration::from_secs(2));
    }
}

fn watch_api(tx: Sender<Cmd>) {
    let address = SocketAddr::from(([127, 0, 0, 1], API_PORT));
    let log_path = library::data_dir().join("eventos.log");
    loop {
        if let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_secs(1)) {
            let _ = tx.send(Cmd::ApiConnected(true));
            read_events(stream, &log_path, &tx);
            let _ = tx.send(Cmd::GoalOver);
            let _ = tx.send(Cmd::InMatch(false));
            let _ = tx.send(Cmd::ApiConnected(false));
        }
        thread::sleep(Duration::from_secs(3));
    }
}

fn read_events(stream: TcpStream, log_path: &Path, tx: &Sender<Cmd>) {
    let _ = fs::create_dir_all(library::data_dir());
    // O registro recomeça a cada conexão, para não crescer sem limite.
    let mut log = fs::File::create(log_path).ok();
    let mut sampled = false;
    let mut in_match = false;
    let messages = serde_json::Deserializer::from_reader(stream).into_iter::<Value>();
    for message in messages {
        let Ok(message) = message else { return };
        let (event, data) = parse(&message);
        // Os eventos muito frequentes ficam fora do registro, menos a primeira amostra.
        let frequent = matches!(event, "UpdateState" | "ClockUpdatedSeconds" | "BallHit");
        let sample = event == "UpdateState" && !std::mem::replace(&mut sampled, true);
        if (!frequent || sample)
            && let Some(log) = log.as_mut()
        {
            let _ = writeln!(log, "{event} {data}");
        }
        // `UpdateState` também conta, caso o app abra no meio de uma partida.
        let now_in_match = match event {
            "MatchCreated" | "MatchInitialized" | "UpdateState" => true,
            "MatchDestroyed" => false,
            _ => in_match,
        };
        if now_in_match != in_match {
            in_match = now_in_match;
            let _ = tx.send(Cmd::InMatch(in_match));
        }
        if ends_goal_music(event) {
            let _ = tx.send(Cmd::GoalOver);
        }
        if event == "GoalScored"
            && let Some(name) = data["Scorer"]["Name"].as_str()
        {
            let _ = tx.send(Cmd::Goal(name.to_owned()));
        }
    }
}

/// O replay acabou. Nem todo gol tem replay, então a contagem do reinício também vale.
fn ends_goal_music(event: &str) -> bool {
    matches!(event, "GoalReplayEnd" | "CountdownBegin" | "MatchDestroyed")
}

/// `Data` pode vir como objeto ou como texto JSON.
fn parse(message: &Value) -> (&str, Value) {
    let event = message["Event"].as_str().unwrap_or("");
    let data = match &message["Data"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        other => other.clone(),
    };
    (event, data)
}

/// Lê o R3 direto do sistema, funciona mesmo com o jogo em foco.
fn watch_controllers(tx: Sender<Cmd>) {
    let open: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
    let mut found = None;
    loop {
        for (path, mut device) in evdev::enumerate() {
            let is_pad = device.supported_keys().is_some_and(|keys| {
                keys.contains(KeyCode::BTN_SOUTH) && keys.contains(KeyCode::BTN_THUMBR)
            });
            if !is_pad || !open.lock().unwrap().insert(path.clone()) {
                continue;
            }
            let (tx, open) = (tx.clone(), open.clone());
            thread::spawn(move || {
                // O erro acontece quando o controle é desconectado.
                while let Ok(events) = device.fetch_events() {
                    for event in events {
                        if let EventSummary::Key(_, KeyCode::BTN_THUMBR, 1) = event.destructure() {
                            let _ = tx.send(Cmd::R3);
                        }
                    }
                }
                open.lock().unwrap().remove(&path);
            });
        }
        let now = !open.lock().unwrap().is_empty();
        if found != Some(now) {
            found = Some(now);
            if tx.send(Cmd::ControllerFound(now)).is_err() {
                return;
            }
        }
        thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_only_when_disabled_and_keeps_line_endings() {
        let off = "[x]\r\nPort=1\r\nPacketSendRate=0\r\n";
        assert_eq!(enabled(off).unwrap(), "[x]\r\nPort=1\r\nPacketSendRate=30\r\n");
        assert!(enabled("PacketSendRate=30\n").is_none());
    }

    #[test]
    fn reads_data_sent_as_text_in_concatenated_messages() {
        let raw = r#"{"Event":"GoalScored","Data":"{\"Scorer\":{\"Name\":\"Ana\"}}"}{"Event":"MatchEnded","Data":{}}"#;
        let messages: Vec<Value> = serde_json::Deserializer::from_str(raw)
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap();
        let (event, data) = parse(&messages[0]);
        assert_eq!(event, "GoalScored");
        assert_eq!(data["Scorer"]["Name"], "Ana");
        assert_eq!(parse(&messages[1]).0, "MatchEnded");
    }
}
