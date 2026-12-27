//! Ordem aleatória: sorteia a próxima música pelo tempo de descanso de cada uma.
//!
//! A metade da lista que tocou por último fica fora do sorteio. Entre as outras,
//! quanto mais tempo sem tocar, maior a chance; as nunca tocadas têm a maior.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

/// Quando cada música tocou pela última vez, contado em músicas tocadas.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct History {
    plays: u64,
    last: HashMap<PathBuf, u64>,
}

impl History {
    /// Anota que a música começou agora.
    pub fn played(&mut self, path: &Path) {
        self.last.insert(path.to_owned(), self.plays);
        self.plays += 1;
    }

    pub fn forget(&mut self, path: &Path) {
        self.last.remove(path);
    }
}

/// A chance de cada música da lista, na mesma ordem.
fn chances(songs: &[PathBuf], history: &History) -> Vec<u64> {
    let count = songs.len() as u64;
    let chance = |path| {
        // Quantas músicas atrás ela tocou: 1 é a última.
        let rest = history.last.get(path).map(|&last| history.plays.saturating_sub(last));
        match rest.unwrap_or(u64::MAX) {
            rest if rest <= count / 2 => 0,
            rest => rest.min(2 * count).pow(2),
        }
    };
    songs.iter().map(chance).collect()
}

/// Sorteia a posição da próxima música. `None` se a lista está vazia.
pub fn draw(songs: &[PathBuf], history: &History, rng: &mut impl Rng) -> Option<usize> {
    let chances = chances(songs, history);
    let total: u64 = chances.iter().sum();
    if total == 0 {
        return None;
    }
    let mut ticket = rng.random_range(0..total);
    chances.iter().position(|&chance| {
        let won = ticket < chance;
        ticket = ticket.saturating_sub(chance);
        won
    })
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::StdRng};

    use super::*;

    fn list(count: usize) -> Vec<PathBuf> {
        (0..count).map(|i| PathBuf::from(i.to_string())).collect()
    }

    /// Toca `times` músicas e devolve as posições sorteadas.
    fn listen(songs: &[PathBuf], history: &mut History, times: usize) -> Vec<usize> {
        let mut rng = StdRng::seed_from_u64(7);
        let mut next = || {
            let place = draw(songs, history, &mut rng).unwrap();
            history.played(&songs[place]);
            place
        };
        (0..times).map(|_| next()).collect()
    }

    #[test]
    fn songs_rest_and_none_is_forgotten_in_any_list_size() {
        for count in [1, 2, 3, 5, 25, 100, 300, 1500] {
            let order = listen(&list(count), &mut History::default(), count * 12);
            let mut last = vec![None; count];
            for (now, &place) in order.iter().enumerate() {
                if let Some(before) = last[place].replace(now) {
                    assert!(now - before > count / 2, "{count}: voltou em {}", now - before);
                    assert!(now - before <= count * 3, "{count}: esperou {}", now - before);
                }
            }
            let first: std::collections::HashSet<_> = order[..count * 2].iter().collect();
            assert_eq!(first.len(), count, "{count}: alguma não tocou em duas voltas");
        }
    }

    #[test]
    fn a_new_song_plays_soon_but_does_not_take_over() {
        let mut songs = list(25);
        let mut history = History::default();
        listen(&songs, &mut history, 200);
        songs.push("nova".into());
        let order = listen(&songs, &mut history, 26);
        let times = order.iter().filter(|&&place| place == 25).count();
        assert!((1..=2).contains(&times), "{times}");
    }

    #[test]
    fn longer_rest_means_better_chance() {
        let songs = list(6);
        let mut history = History::default();
        // A lista já foi maior: o que saiu dela não atrapalha.
        history.played(Path::new("apagada"));
        for i in [4, 3, 2, 1, 0] {
            history.played(&songs[i]);
        }
        // As três últimas descansam e a 5 nunca tocou.
        assert_eq!(chances(&songs, &history), [0, 0, 0, 16, 25, 144]);
        // Mesmo escolhendo sempre a mesma, sobra o que sortear.
        for _ in 0..50 {
            history.played(&songs[0]);
        }
        assert_eq!(chances(&songs, &history), [0, 144, 144, 144, 144, 144]);
        let saved = serde_json::to_string(&history).unwrap();
        let back: History = serde_json::from_str(&saved).unwrap();
        assert_eq!(chances(&songs, &back), chances(&songs, &history));
        assert_eq!(draw(&[], &history, &mut rand::rng()), None);
    }
}
