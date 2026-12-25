//! Descobre o nome do jogador quando o campo da janela está vazio.
//! Ordem: registro do jogo (`Launch.log`), Heroic e launcher oficial da Epic.
//!
//! O registro também guarda a senha temporária do login: daqui só sai o nome.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde_json::Value;

const LOGS: &str = "Documents/My Games/Rocket League/TAGame/Logs";

pub fn detect() -> Option<String> {
    from_game_logs(&prefixes())
        .or_else(from_heroic)
        .or_else(from_epic_launcher)
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

/// Pastas do Wine/Proton onde o jogo pode estar.
fn prefixes() -> Vec<PathBuf> {
    let mut found = running_game_prefixes();
    // Heroic.
    if let Some(prefix) = dirs::config_dir()
        .and_then(|d| crate::game::read_json(d.join("heroic/GamesConfig/Sugar.json")))
        .and_then(|v| v["Sugar"]["winePrefix"].as_str().map(PathBuf::from))
    {
        found.push(prefix);
    }
    if let Some(home) = dirs::home_dir() {
        // Steam, e o padrão do umu (usado pelo launcher da Epic).
        found.push(home.join(".local/share/Steam/steamapps/compatdata/252950/pfx"));
        found.extend(entries(&home.join("Games/umu")));
    }
    found
}

/// Com o jogo aberto, o próprio processo diz qual pasta usa, seja qual for o launcher.
fn running_game_prefixes() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for process in entries(Path::new("/proc")) {
        let is_game = fs::read(process.join("cmdline")).is_ok_and(|c| {
            String::from_utf8_lossy(&c)
                .to_ascii_lowercase()
                .contains("rocketleague.exe")
        });
        if !is_game {
            continue;
        }
        let Ok(environ) = fs::read(process.join("environ")) else {
            continue;
        };
        for variable in environ.split(|&b| b == 0) {
            let variable = String::from_utf8_lossy(variable);
            if let Some(path) = variable.strip_prefix("WINEPREFIX=") {
                found.push(path.into());
            } else if let Some(path) = variable.strip_prefix("STEAM_COMPAT_DATA_PATH=") {
                found.push(Path::new(path).join("pfx"));
            }
        }
    }
    found
}

/// Lê como texto mesmo que o arquivo esteja em UTF-16.
fn read_text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(match bytes.strip_prefix(&[0xff, 0xfe]) {
        Some(wide) => {
            let units = wide.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
            char::decode_utf16(units).filter_map(Result::ok).collect()
        }
        None => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn clean(name: &str) -> Option<String> {
    let name = name.trim().trim_matches('"').trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// O argumento que o launcher passa ao jogo. O nome pode ter espaços.
fn from_argument(text: &str) -> Option<String> {
    let rest = text.lines().find_map(|l| l.split_once("-epicusername="))?.1;
    match rest.strip_prefix('"') {
        Some(quoted) => clean(quoted.split('"').next()?),
        None => clean(rest.split(" -").next()?),
    }
}

/// Na Steam não há o argumento, mas o nome aparece ao carregar os mapas.
fn from_map_url(text: &str) -> Option<String> {
    let line = text.lines().rfind(|l| l.contains("LoadMap:") && l.contains("?Name="))?;
    clean(line.split_once("?Name=")?.1.split('?').next()?)
}

/// Do registro mais novo para o mais antigo.
fn from_game_logs(prefixes: &[PathBuf]) -> Option<String> {
    let mut logs: Vec<(SystemTime, PathBuf)> = prefixes
        .iter()
        .flat_map(|prefix| entries(&prefix.join("drive_c/users")))
        .flat_map(|user| entries(&user.join(LOGS)))
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy();
                n.starts_with("Launch") && n.ends_with(".log")
            })
        })
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    logs.sort_by(|a, b| b.cmp(a));
    logs.iter().find_map(|(_, path)| {
        let text = read_text(path)?;
        from_argument(&text).or_else(|| from_map_url(&text))
    })
}

fn from_heroic() -> Option<String> {
    let file = dirs::config_dir()?.join("heroic/legendaryConfig/legendary/user.json");
    clean(crate::game::read_json(file)?["displayName"].as_str()?)
}

/// Launcher novo da Epic para Linux. O formato dele não é documentado, então
/// procuramos o nome nos registros e nas configurações. Não testado com ele.
fn from_epic_launcher() -> Option<String> {
    let home = dirs::home_dir()?;
    [
        dirs::data_dir()?.join("com.epicgames.eglv2"),
        home.join(".var/app/com.epicgames.eglv2/data/com.epicgames.eglv2"),
    ]
    .into_iter()
    .find_map(|dir| from_epic_dir(&dir))
}

fn from_epic_dir(dir: &Path) -> Option<String> {
    entries(&dir.join("logs"))
        .find_map(|log| read_text(&log).and_then(|t| from_argument(&t)))
        .or_else(|| {
            entries(&dir.join("settings"))
                .find_map(|file| crate::game::read_json(file).and_then(|v| display_name(&v)))
        })
}

/// Procura o campo em qualquer nível do JSON.
fn display_name(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => map
            .iter()
            .find_map(|(key, v)| {
                let key = key.replace('_', "").to_ascii_lowercase();
                (key == "displayname").then(|| clean(v.as_str()?)).flatten()
            })
            .or_else(|| map.values().find_map(display_name)),
        Value::Array(list) => list.iter().find_map(display_name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_from_the_launch_argument() {
        let line = "Log: Command line: -AUTH_PASSWORD=x -epicusername=Ana Maria -epicuserid=1";
        assert_eq!(from_argument(line).unwrap(), "Ana Maria");
        let quoted = "-epicusername=\"Zé -x\" -epicuserid=1";
        assert_eq!(from_argument(quoted).unwrap(), "Zé -x");
        assert!(from_argument("-epicusername= -epicuserid=1").is_none());
    }

    #[test]
    fn reads_the_name_from_game_logs_and_launcher_files() {
        let root = std::env::temp_dir().join(format!("rocket-music-nome-{}", std::process::id()));
        let logs = root.join("pfx/drive_c/users/steamuser").join(LOGS);
        fs::create_dir_all(&logs).unwrap();
        let prefixes = [root.join("pfx")];
        assert!(from_game_logs(&prefixes).is_none());
        fs::write(logs.join("Launch.log"), "Log: LoadMap: MENU_Main_p?closed?Name=Bia\n").unwrap();
        assert_eq!(from_game_logs(&prefixes).unwrap(), "Bia");

        let settings = root.join("egl/settings");
        fs::create_dir_all(&settings).unwrap();
        fs::write(settings.join("a.json"), r#"{"account":{"display_name":"Caio"}}"#).unwrap();
        assert_eq!(from_epic_dir(&root.join("egl")).unwrap(), "Caio");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore]
    fn neste_computador() {
        println!("registro: {:?}", from_game_logs(&prefixes()));
        println!("heroic: {:?}", from_heroic());
        println!("escolhido: {:?}", detect());
    }
}
