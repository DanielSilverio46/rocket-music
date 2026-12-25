//! As frequências da música neste instante, para as barras do fundo.
//! Só é calculado quando a janela desenha: durante a partida não custa nada.

use std::f32::consts::TAU;

use crate::beat::Beat;

pub const BARS: usize = 30;
/// Amostras analisadas de uma vez: uns 90 ms, para separar bem os graves.
const SIZE: usize = 4096;
/// Do grave mais fundo ao brilho dos pratos, em Hz.
const LOWEST: f32 = 45.0;
const HIGHEST: f32 = 14_000.0;
/// Diferença entre uma barra cheia e uma vazia, em dB.
const RANGE: f32 = 34.0;
/// Os agudos têm menos força que os graves em quase toda música: ganho por oitava, em dB.
const TILT: f32 = 3.5;

pub struct Spectrum {
    /// Altura de cada barra, de 0 a 1, do grave para o agudo.
    pub bars: [f32; BARS],
    /// O pico recente, em dB: a altura é relativa à música.
    loudest: f32,
    window: Vec<f32>,
    turns: Vec<(f32, f32)>,
}

impl Default for Spectrum {
    fn default() -> Self {
        let angle = |i: usize| TAU * i as f32 / SIZE as f32;
        Self {
            bars: [0.0; BARS],
            loudest: QUIET,
            window: (0..SIZE).map(|i| 0.5 - 0.5 * angle(i).cos()).collect(),
            turns: (0..SIZE / 2).map(|i| (angle(i).cos(), -angle(i).sin())).collect(),
        }
    }
}

/// Abaixo disto, em dB, conta como silêncio.
const QUIET: f32 = -50.0;

impl Spectrum {
    /// Atualiza as barras para este ponto da música, em segundos.
    pub fn follow(&mut self, beat: &Beat, position: f32, step: f32) {
        let mut wave = vec![(0.0, 0.0); SIZE];
        let rate = beat.around(position, &mut wave);
        for (value, window) in wave.iter_mut().zip(&self.window) {
            value.0 *= window;
        }
        self.transform(&mut wave);
        // Um tom puro no volume máximo dá 1.
        let force = |bin: usize| wave[bin].0.hypot(wave[bin].1) * 4.0 / SIZE as f32;

        let edge = |i: usize| LOWEST * (HIGHEST / LOWEST).powf(i as f32 / BARS as f32);
        let mut levels = [f32::MIN; BARS];
        for (i, level) in levels.iter_mut().enumerate() {
            let bin = |hz: f32| (hz * SIZE as f32 / rate).min(SIZE as f32 / 2.0 - 2.0);
            let (from, to) = (bin(edge(i)), bin(edge(i + 1)));
            // Nos graves a barra é mais estreita que uma medida: usa o valor entre duas.
            let middle = (from + to) / 2.0;
            let (low, part) = (middle as usize, middle.fract());
            let between = force(low) * (1.0 - part) + force(low + 1) * part;
            let strongest = (from.ceil() as usize..=to as usize).map(force).fold(between, f32::max);
            let octaves = (edge(i) / LOWEST).log2();
            *level = 20.0 * strongest.max(1e-6).log10() + TILT * octaves;
        }
        let top = levels.iter().copied().fold(QUIET, f32::max);
        self.loudest = top.max(self.loudest - 4.0 * step);
        for (bar, level) in self.bars.iter_mut().zip(levels) {
            let target = (1.0 + (level - self.loudest) / RANGE).clamp(0.0, 1.0);
            // Pula depressa e cai mais devagar.
            let time = if target > *bar { 0.025 } else { 0.16 };
            *bar += (target - *bar) * (1.0 - (-step / time).exp());
        }
    }

    /// Sem música, as barras descem. Devolve se ainda há o que mostrar.
    pub fn fall(&mut self, step: f32) -> bool {
        for bar in &mut self.bars {
            *bar = (*bar * (-step / 0.16).exp() - 0.002).max(0.0);
        }
        self.bars.iter().any(|&bar| bar > 0.0)
    }

    /// Transformada rápida de Fourier, no lugar.
    fn transform(&self, wave: &mut [(f32, f32)]) {
        let bits = SIZE.trailing_zeros();
        for i in 0..SIZE {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                wave.swap(i, j);
            }
        }
        let mut half = 1;
        while half < SIZE {
            for block in wave.chunks_exact_mut(half * 2) {
                let (left, right) = block.split_at_mut(half);
                for (k, (a, b)) in left.iter_mut().zip(right).enumerate() {
                    let (cos, sin) = self.turns[k * (SIZE / 2 / half)];
                    let turned = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                    *b = (a.0 - turned.0, a.1 - turned.1);
                    *a = (a.0 + turned.0, a.1 + turned.1);
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beat::tests::{play, sound};

    /// As barras depois de meio segundo de um som.
    fn bars(wave: impl Fn(f32) -> f32) -> [f32; BARS] {
        let beat = play(sound(1.0, wave));
        let mut spectrum = Spectrum::default();
        for frame in 0..30 {
            spectrum.follow(&beat, 0.2 + frame as f32 / 60.0, 1.0 / 60.0);
        }
        spectrum.bars
    }

    fn bar_of(hz: f32) -> usize {
        ((hz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BARS as f32) as usize
    }

    #[test]
    fn each_tone_raises_its_own_bar_at_any_volume() {
        for hz in [60.0, 220.0, 1000.0, 5000.0, 12_000.0] {
            for volume in [0.8, 0.05] {
                let bars = bars(|t| volume * (TAU * hz * t).sin());
                let highest = (0..BARS).max_by(|&a, &b| bars[a].total_cmp(&bars[b])).unwrap();
                assert_eq!(highest, bar_of(hz), "{hz} Hz: {bars:?}");
                assert!(bars[highest] > 0.9);
                let far = (0..BARS).filter(|i| i.abs_diff(highest) > 4);
                assert!(far.map(|i| bars[i]).all(|b| b < 0.15), "{hz} Hz: {bars:?}");
            }
        }
    }

    #[test]
    fn silence_is_flat_and_the_bars_fall_when_the_music_stops() {
        assert!(bars(|_| 0.0).iter().all(|&b| b == 0.0));
        let mut spectrum = Spectrum { bars: [1.0; BARS], ..Default::default() };
        let frames = (0..200).take_while(|_| spectrum.fall(1.0 / 60.0)).count();
        assert!((20..90).contains(&frames), "{frames}");
    }
}
