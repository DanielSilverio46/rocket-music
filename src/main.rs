mod albums;
mod beat;
mod card;
mod download;
mod engine;
mod game;
mod game_art;
mod game_songs;
mod lettering;
mod library;
mod loudness;
mod menu;
mod metadata;
mod overlay;
mod player;
mod shuffle;
mod spectrum;
mod theme;
mod tracks;
mod tray;
mod ui;
mod wem;
mod widgets;

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
};

use eframe::egui;
use ksni::blocking::TrayMethods;

fn socket_path() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(library::data_dir)
        .join("rocket-music.sock")
}

/// Garante uma só cópia rodando. Devolve `None` se outra já existe (e a traz para a frente).
fn single_instance() -> Option<UnixListener> {
    let path = socket_path();
    if let Ok(mut other) = UnixStream::connect(&path) {
        let _ = other.write_all(b"abrir");
        return None;
    }
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(path).ok()
}

fn main() -> eframe::Result {
    // No Wayland não dá para esconder a janela; pelo XWayland dá.
    if std::env::var_os("DISPLAY").is_some() {
        // SAFETY: ainda não existe nenhuma outra thread.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
    let Some(listener) = single_instance() else {
        return Ok(());
    };

    theme::watch_motion(|on| widgets::MOTION.store(on, Ordering::Relaxed));
    let (tx, shared) = engine::start();
    game::start(tx.clone());
    overlay::start(shared.clone());

    let window = ui::Window::default();
    let for_socket = window.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 16]);
            for_socket.show();
        }
    });

    let tray = tray::Tray {
        window: window.clone(),
        dark: true,
    }
    .spawn();
    match &tray {
        Ok(handle) => {
            window.tray_available.store(true, Ordering::Relaxed);
            let handle = handle.clone();
            theme::watch(move |dark| {
                handle.update(|tray| tray.dark = dark);
            });
        }
        Err(e) => shared.lock().unwrap().error = format!("Bandeja indisponível: {e}"),
    }

    let icon = egui::IconData {
        rgba: tray::icon_rgba(128),
        width: 128,
        height: 128,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rocket Music")
            .with_app_id("rocket-music")
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([720.0, 540.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        "Rocket Music",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, tx, shared, window)))),
    )
}
