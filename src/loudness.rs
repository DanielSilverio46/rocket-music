//! Normalização de volume: mede o volume percebido (LUFS, EBU R128) de cada
//! música e ajusta só na reprodução, sem alterar os arquivos.

use std::{path::Path, path::PathBuf, sync::mpsc, thread};

use ebur128::{EbuR128, Mode};
use serde::{Deserialize, Serialize};

use crate::library;

/// Volume alvo das músicas e da música de gol (LUFS).
pub const MUSIC_TARGET: f64 = -16.0;
pub const GOAL_TARGET: f64 = -13.0;
/// O pico não passa disto (dB), para não distorcer.
const CEILING: f64 = -1.0;
/// Músicas muito baixas sobem no máximo isto (dB).
const MAX_BOOST: f64 = 12.0;
/// O volume típico das músicas do jogo, enquanto a medida de uma não chega.
pub const TYPICAL: Loudness = Loudness { lufs: -9.0, peak: 1.0 };

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Loudness {
    pub lufs: f64,
    /// Maior amplitude da música (1.0 é o máximo digital).
    pub peak: f64,
}

/// Multiplicador de volume para chegar no alvo. Quando o pico não deixa,
/// a música fica um pouco mais baixa que o alvo.
pub fn gain(loudness: Loudness, target: f64) -> f32 {
    let Loudness { lufs, peak } = loudness;
    if !lufs.is_finite() || peak <= 0.0 {
        return 1.0;
    }
    let db = (target - lufs)
        .min(MAX_BOOST)
        .min(CEILING - 20.0 * peak.log10());
    10f64.powf(db / 20.0) as f32
}

fn measure(path: &Path) -> Option<Loudness> {
    let mut source = library::open(path).ok()?;
    let channels = u32::from(source.channels().get());
    let rate = source.sample_rate().get();
    let mut meter = EbuR128::new(channels, rate, Mode::I | Mode::TRUE_PEAK).ok()?;
    let size = channels as usize * 4096;
    let mut block = Vec::with_capacity(size);
    loop {
        block.clear();
        block.extend(source.by_ref().take(size));
        let whole = block.len() - block.len() % channels as usize;
        if whole == 0 {
            break;
        }
        meter.add_frames_f32(&block[..whole]).ok()?;
    }
    let peak = (0..channels)
        .filter_map(|c| meter.true_peak(c).ok())
        .fold(0.0, f64::max);
    let lufs = meter.loudness_global().ok()?;
    // Silêncio não tem medida.
    lufs.is_finite().then_some(Loudness { lufs, peak })
}

/// Mede numa thread própria, porque leva alguns segundos por lista.
pub fn worker<T: Send + 'static>(
    reply: mpsc::Sender<T>,
    message: fn(PathBuf, Loudness) -> T,
) -> mpsc::Sender<PathBuf> {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    thread::spawn(move || {
        for path in rx {
            if let Some(loudness) = measure(&path)
                && reply.send(message(path, loudness)).is_err()
            {
                return;
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(gain: f32) -> f64 {
        20.0 * f64::from(gain).log10()
    }

    #[test]
    fn reaches_the_target_within_peak_and_boost_limits() {
        let loud = Loudness { lufs: -8.0, peak: 1.0 };
        assert!((db(gain(loud, MUSIC_TARGET)) + 8.0).abs() < 1e-4);
        assert!((db(gain(loud, GOAL_TARGET)) + 5.0).abs() < 1e-4);
        // Pico alto: sobe só até o teto de -1 dB.
        let peaky = Loudness { lufs: -24.0, peak: 1.0 };
        assert!((db(gain(peaky, MUSIC_TARGET)) + 1.0).abs() < 1e-4);
        let quiet = Loudness { lufs: -40.0, peak: 0.01 };
        assert!((db(gain(quiet, MUSIC_TARGET)) - 12.0).abs() < 1e-4);
    }

    /// Mede as músicas do app e mostra o ajuste de cada uma.
    #[test]
    #[ignore]
    fn medidas() {
        for song in crate::library::Library::load().songs {
            let l = measure(&song).unwrap();
            println!(
                "{:6.1} LUFS pico {:.2} | música {:+.1} dB, gol {:+.1} dB | {}",
                l.lufs,
                l.peak,
                db(gain(l, MUSIC_TARGET)),
                db(gain(l, GOAL_TARGET)),
                crate::library::title(&song)
            );
        }
    }
}
