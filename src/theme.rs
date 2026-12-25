//! Tema claro ou escuro e animações do sistema, pelo portal do freedesktop (GNOME e KDE).

use std::thread;

use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedValue, Value},
};

const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// No portal, 1 é escuro; 2 é claro e 0 é o padrão (claro no GNOME).
fn is_dark(value: &Value) -> bool {
    match value {
        // Algumas versões embrulham o valor em outra variante.
        Value::Value(inner) => is_dark(inner),
        Value::U32(scheme) => *scheme == 1,
        _ => false,
    }
}

/// Chama `on_change` com o tema atual e de novo a cada mudança.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) {
    thread::spawn(move || {
        // Sem o portal, o ícone fica claro, que é o certo para barras escuras.
        if let Err(e) = follow(on_change) {
            eprintln!("Não consegui ler o tema do sistema: {e}");
        }
    });
}

/// Avisa se o sistema está com as animações ligadas. Só o GNOME informa isto.
pub fn watch_motion(found: impl FnOnce(bool) + Send + 'static) {
    thread::spawn(move || {
        if let Some(on) = motion() {
            found(on);
        }
    });
}

fn motion() -> Option<bool> {
    let connection = Connection::session().ok()?;
    let portal = settings(&connection).ok()?;
    let key = ("org.gnome.desktop.interface", "enable-animations");
    let value: OwnedValue = portal.call("ReadOne", &key).ok()?;
    match &*value {
        Value::Bool(on) => Some(*on),
        Value::Value(inner) => inner.downcast_ref::<bool>().ok(),
        _ => None,
    }
}

fn settings(connection: &Connection) -> zbus::Result<Proxy<'static>> {
    Proxy::new(
        connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
}

fn follow(on_change: impl Fn(bool)) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let portal = settings(&connection)?;
    // Assina antes de ler, para não perder uma troca no meio.
    let changes = portal.receive_signal("SettingChanged")?;
    // `Read` é o método antigo, para portais sem `ReadOne`.
    let current: OwnedValue = portal
        .call("ReadOne", &(NAMESPACE, KEY))
        .or_else(|_| portal.call("Read", &(NAMESPACE, KEY)))?;
    on_change(is_dark(&current));
    for message in changes {
        let body = message.body();
        let Ok((namespace, key, value)) = body.deserialize::<(String, String, Value)>() else {
            continue;
        };
        if namespace == NAMESPACE && key == KEY {
            on_change(is_dark(&value));
        }
    }
    Ok(())
}
