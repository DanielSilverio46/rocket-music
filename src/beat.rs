//! Acha a batida nos graves da música enquanto ela toca, para o medidor de boost.
//! Mede antes do volume: o efeito é o mesmo com o som baixo.

use std::{
    f32::consts::TAU,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::Duration,
};

use rodio::{ChannelCount, Sample, SampleRate, Source, source::SeekError};

/// Medidas por segundo de música.
const RATE: f32 = 100.0;
/// Quantas ficam guardadas: sobra para o áudio que é preparado antes de sair.
const SLOTS: usize = 512;
/// Amostras guardadas para o espectro: mais de um segundo.
const SAMPLES: usize = 1 << 16;
/// Os graves, onde ficam o bumbo e o baixo, em Hz.
const BASS: f32 = 140.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Level {
    /// Pula para perto de 1 na batida e cai logo em seguida.
    pub kick: f32,
    /// De 0 a 1, quão cheio está este trecho perto do resto da música.
    pub energy: f32,
}

/// As últimas medidas e amostras de uma música. Quem toca escreve e a janela lê, sem
/// travar o áudio.
pub struct Beat {
    levels: Box<[AtomicU32]>,
    samples: Box<[AtomicU32]>,
    /// Quantas amostras já passaram, e quantas são por segundo.
    heard: AtomicUsize,
    rate: AtomicU32,
}

impl Default for Beat {
    fn default() -> Self {
        let empty = |size| (0..size).map(|_| AtomicU32::new(0)).collect();
        Self {
            levels: empty(SLOTS),
            samples: empty(SAMPLES),
            heard: AtomicUsize::new(0),
            rate: AtomicU32::new(44_100),
        }
    }
}

impl Beat {
    fn set(&self, index: usize, level: Level) {
        let pack = |v: f32| (v.clamp(0.0, 1.0) * 65535.0) as u32;
        let both = pack(level.kick) << 16 | pack(level.energy);
        self.levels[index % SLOTS].store(both, Ordering::Relaxed);
    }

    fn hear(&self, sample: f32, rate: u32) {
        let index = self.heard.load(Ordering::Relaxed);
        self.samples[index % SAMPLES].store(sample.to_bits(), Ordering::Relaxed);
        self.rate.store(rate, Ordering::Relaxed);
        self.heard.store(index + 1, Ordering::Release);
    }

    /// Preenche a parte real com as amostras em volta deste ponto, em segundos, com zero
    /// onde não há nenhuma. Devolve quantas são por segundo.
    pub fn around(&self, position: f32, wave: &mut [(f32, f32)]) -> f32 {
        let heard = self.heard.load(Ordering::Acquire);
        let rate = self.rate.load(Ordering::Relaxed) as f32;
        let first = (f64::from(position) * f64::from(rate)) as isize - wave.len() as isize / 2;
        for (i, value) in (first..).zip(wave) {
            let known = i >= 0 && (i as usize) < heard && heard - (i as usize) < SAMPLES;
            let bits = if known { self.samples[i as usize % SAMPLES].load(Ordering::Relaxed) } else { 0 };
            *value = (f32::from_bits(bits), 0.0);
        }
        rate
    }

    /// A medida neste ponto da música, em segundos.
    pub fn at(&self, position: f32) -> Level {
        let index = (position.max(0.0) * RATE) as usize;
        let both = self.levels[index % SLOTS].load(Ordering::Relaxed);
        Level {
            kick: (both >> 16) as f32 / 65535.0,
            energy: (both & 0xffff) as f32 / 65535.0,
        }
    }
}

/// Quanto sobra de um valor depois de uma medida, se ele cai em `secs`.
fn decay(secs: f32) -> f32 {
    (-1.0 / (secs * RATE)).exp()
}

/// Transforma amostras em medidas.
#[derive(Default)]
struct Meter {
    /// Duas passagens do filtro que deixa só os graves.
    low: [f32; 2],
    bass_sum: f32,
    full_sum: f32,
    count: u32,
    bass: f32,
    /// Nível recente dos graves: a batida é o que sobe acima dele.
    usual: f32,
    rise_peak: f32,
    bass_peak: f32,
    full: f32,
    full_peak: f32,
    kick: f32,
}

impl Meter {
    fn add(&mut self, sample: f32, rate: f32) {
        let step = 1.0 - (-TAU * BASS / rate).exp();
        self.low[0] += step * (sample - self.low[0]);
        self.low[1] += step * (self.low[0] - self.low[1]);
        self.bass_sum += self.low[1] * self.low[1];
        self.full_sum += sample * sample;
        self.count += 1;
    }

    fn finish(&mut self) -> Level {
        let count = self.count.max(1) as f32;
        let bass = (self.bass_sum / count).sqrt();
        let full = (self.full_sum / count).sqrt();
        (self.bass_sum, self.full_sum, self.count) = (0.0, 0.0, 0);

        // Sobe na hora e desce devagar, para a onda do grave não contar como batida.
        self.bass = bass.max(self.bass * decay(0.06));
        let rise = (self.bass - self.usual).max(0.0);
        self.usual += (self.bass - self.usual) * (1.0 - decay(0.25));
        self.rise_peak = rise.max(self.rise_peak * decay(4.0));
        self.bass_peak = self.bass.max(self.bass_peak * decay(12.0));
        // O tamanho da batida é relativo à música; num grave parado não há batida.
        let scale = self.rise_peak.max(self.bass_peak * 0.25).max(0.004);
        let t = ((rise / scale - 0.35) / 0.45).clamp(0.0, 1.0);
        self.kick = (t * t * (3.0 - 2.0 * t)).max(self.kick * decay(0.12));

        self.full += (full - self.full) * (1.0 - decay(0.4));
        self.full_peak = self.full.max(self.full_peak * decay(30.0));
        let energy = self.full / self.full_peak.max(0.01);
        Level { kick: self.kick, energy }
    }
}

/// Deixa o som passar igual, medindo no caminho.
pub struct Listen<S> {
    source: S,
    beat: Arc<Beat>,
    meter: Meter,
    channel: u16,
    mono: f32,
    /// Quadros já tocados, em segundos, e medidas já feitas.
    time: f64,
    done: usize,
}

impl<S: Source> Listen<S> {
    pub fn new(source: S) -> (Self, Arc<Beat>) {
        let beat = Arc::new(Beat::default());
        let listen = Self {
            source,
            beat: beat.clone(),
            meter: Meter::default(),
            channel: 0,
            mono: 0.0,
            time: 0.0,
            done: 0,
        };
        (listen, beat)
    }
}

impl<S: Source> Iterator for Listen<S> {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Sample> {
        // Lidos antes: a amostra ainda é do trecho atual.
        let (channels, rate) = (self.source.channels().get(), self.source.sample_rate().get());
        let sample = self.source.next()?;
        self.mono += sample;
        self.channel += 1;
        if self.channel >= channels {
            let mono = self.mono / f32::from(channels);
            self.beat.hear(mono, rate);
            self.meter.add(mono, rate as f32);
            (self.mono, self.channel) = (0.0, 0);
            self.time += 1.0 / f64::from(rate);
            if self.time * f64::from(RATE) >= (self.done + 1) as f64 {
                self.beat.set(self.done, self.meter.finish());
                self.done += 1;
            }
        }
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}

impl<S: Source> Source for Listen<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)?;
        (self.channel, self.mono) = (0, 0.0);
        self.time = position.as_secs_f64();
        self.done = (self.time * f64::from(RATE)) as usize;
        let frame = self.time * f64::from(self.source.sample_rate().get());
        self.beat.heard.store(frame as usize, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use std::num::NonZero;

    use rodio::{Decoder, buffer::SamplesBuffer};

    use super::*;

    const HZ: u32 = 44100;

    /// Todas as medidas de um som, na ordem.
    fn levels(source: impl Source) -> Vec<Level> {
        let (mut listen, beat) = Listen::new(source);
        let mut levels = Vec::new();
        while listen.next().is_some() {
            if listen.done > levels.len() {
                levels.push(beat.at((levels.len() as f32 + 0.5) / RATE));
            }
        }
        levels
    }

    /// Som estéreo feito de uma função do tempo.
    pub fn sound(secs: f32, wave: impl Fn(f32) -> f32) -> SamplesBuffer {
        let samples: Vec<f32> = (0..(secs * HZ as f32) as u32)
            .flat_map(|i| [wave(i as f32 / HZ as f32); 2])
            .collect();
        SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(HZ).unwrap(), samples)
    }

    /// O que fica guardado depois de tocar um som inteiro.
    pub fn play(source: impl Source) -> Arc<Beat> {
        let (listen, beat) = Listen::new(source);
        listen.for_each(drop);
        beat
    }

    /// Bumbo a cada meio segundo, com um acorde agudo sempre soando.
    fn drums(volume: f32) -> SamplesBuffer {
        sound(8.0, move |t| {
            let since = t % 0.5;
            let kick = (TAU * 60.0 * since).sin() * (-since * 18.0).exp();
            volume * (0.6 * kick + 0.2 * (TAU * 880.0 * t).sin())
        })
    }

    /// Instantes em que a batida acende.
    fn hits(levels: &[Level]) -> Vec<f32> {
        let lit = |i: usize| levels[i].kick >= 0.5;
        (0..levels.len())
            .filter(|&i| lit(i) && (i == 0 || !lit(i - 1)))
            .map(|i| i as f32 / RATE)
            .collect()
    }

    #[test]
    fn lights_up_once_on_each_kick_at_any_volume() {
        for volume in [1.0, 0.1] {
            let hits = hits(&levels(drums(volume)));
            assert_eq!(hits.len(), 16, "{hits:?}");
            for (i, hit) in hits.iter().enumerate() {
                let late = hit - i as f32 * 0.5;
                assert!((0.0..0.04).contains(&late), "batida {i} em {hit}");
            }
        }
    }

    #[test]
    fn a_steady_bass_note_is_not_a_beat() {
        let levels = levels(sound(6.0, |t| 0.5 * (TAU * 55.0 * t).sin()));
        assert!(levels[100..].iter().all(|l| l.kick < 0.1));
    }

    #[test]
    fn quiet_parts_have_less_energy_and_silence_has_no_beat() {
        let wave = |t: f32| (TAU * 440.0 * t).sin() * if t < 4.0 { 0.5 } else { 0.05 };
        let parts = levels(sound(8.0, wave));
        assert!(parts[350].energy > 0.9 && parts[750].energy < 0.2);
        assert!(levels(sound(2.0, |_| 0.0)).iter().all(|l| l.kick == 0.0));
    }

    #[test]
    fn the_sound_passes_unchanged() {
        let (listen, _) = Listen::new(drums(1.0));
        assert!(listen.eq(drums(1.0)));
    }

    /// Mostra as batidas por minuto que saem das músicas do app:
    /// `cargo test --release batidas -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn batidas() {
        let songs = crate::library::Library::load().songs;
        let threads: Vec<_> = songs
            .into_iter()
            .map(|song| {
                std::thread::spawn(move || {
                    let file = std::fs::File::open(&song).unwrap();
                    let start = std::time::Instant::now();
                    let levels = levels(Decoder::try_from(file).unwrap());
                    let time = start.elapsed();
                    // O intervalo em que a batida mais se repete.
                    let kick = |i: usize| levels[i].kick - 0.2;
                    let score = |lag: usize| -> f32 {
                        (0..levels.len() - lag).map(|i| kick(i) * kick(i + lag)).sum()
                    };
                    let best = (30..100).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap();
                    let minutes = levels.len() as f32 / RATE / 60.0;
                    format!(
                        "{:>4.0} bpm {:>4.0} acesas/min {:>6.0?} {}",
                        60.0 * RATE / best as f32,
                        hits(&levels).len() as f32 / minutes,
                        time,
                        crate::library::title(&song)
                    )
                })
            })
            .collect();
        for thread in threads {
            println!("{}", thread.join().unwrap());
        }
    }
}
