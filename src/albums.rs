//! Álbuns montados sozinhos, a partir dos dados de cada música da lista.
//!
//! Duas músicas são do mesmo álbum quando têm o mesmo grupo de lançamento no
//! MusicBrainz (edições com nomes diferentes) ou o mesmo nome de álbum.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

/// Uma música sozinha continua solta na lista.
const SMALLEST: usize = 2;

/// O que os dados de uma música dizem sobre o álbum dela; vazio se não dizem.
#[derive(Clone, Default)]
pub struct Tagged {
    pub name: String,
    pub group: String,
}

#[derive(Debug, PartialEq)]
pub enum Entry {
    /// Posição da música na lista.
    Song(usize),
    Album {
        /// Identifica o álbum entre um quadro e outro, para lembrar se está aberto.
        key: String,
        name: String,
        /// Posições das músicas, na ordem da lista.
        songs: Vec<usize>,
    },
}

#[derive(Default)]
struct Found<'a> {
    names: Vec<&'a str>,
    songs: Vec<usize>,
}

/// O nome para comparar: sem diferença de maiúsculas, espaços ou formas do Unicode.
fn fold(name: &str) -> String {
    let name: String = name.nfkc().flat_map(char::to_lowercase).collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A lista como aparece na janela: os álbuns no alto e as músicas soltas embaixo, cada
/// parte na ordem em que entrou.
pub fn arrange<'a>(songs: impl IntoIterator<Item = &'a Tagged>) -> Vec<Entry> {
    let (mut groups, mut names) = (HashMap::new(), HashMap::new());
    let mut albums: Vec<Found> = Vec::new();
    let mut belongs = Vec::new();
    for (i, song) in songs.into_iter().enumerate() {
        let name = fold(&song.name);
        if name.is_empty() {
            belongs.push(None);
            continue;
        }
        let known = groups.get(&song.group).or_else(|| names.get(&name)).copied();
        let album = known.unwrap_or_else(|| {
            albums.push(Found::default());
            albums.len() - 1
        });
        if !song.group.is_empty() {
            groups.insert(song.group.clone(), album);
        }
        names.insert(name, album);
        albums[album].names.push(song.name.trim());
        albums[album].songs.push(i);
        belongs.push(Some(album));
    }

    let mut list = Vec::new();
    for (i, album) in belongs.into_iter().enumerate() {
        match album.map(|a| &albums[a]) {
            Some(found) if found.songs.len() >= SMALLEST => {
                if found.songs[0] == i {
                    // O nome mais comum entre as edições; no empate, o que veio antes.
                    let count = |name| found.names.iter().filter(|n| **n == name).count();
                    let name = found.names.iter().copied().rev().max_by_key(|&n| count(n));
                    let name = name.unwrap_or_default();
                    list.push(Entry::Album {
                        key: fold(found.names[0]),
                        name: name.to_owned(),
                        songs: found.songs.clone(),
                    });
                }
            }
            _ => list.push(Entry::Song(i)),
        }
    }
    list.sort_by_key(|entry| matches!(entry, Entry::Song(_)));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(name: &str, group: &str) -> Tagged {
        Tagged { name: name.into(), group: group.into() }
    }

    fn album(key: &str, name: &str, songs: &[usize]) -> Entry {
        Entry::Album { key: key.into(), name: name.into(), songs: songs.to_vec() }
    }

    #[test]
    fn albums_come_first_and_loose_songs_after() {
        let songs = [
            tagged("", ""),
            tagged("Undertale", ""),
            tagged("Sozinha", "s"),
            tagged("  ＵＮＤＥＲＴＡＬＥ ", ""),
            tagged("", ""),
        ];
        let expected = [
            album("undertale", "Undertale", &[1, 3]),
            Entry::Song(0),
            Entry::Song(2),
            Entry::Song(4),
        ];
        assert_eq!(arrange(&songs), expected);
    }

    #[test]
    fn editions_with_other_names_join_by_the_release_group() {
        let songs = [
            tagged("Persona5 Original Soundtrack", "p5"),
            tagged("『ペルソナ5』サウンドトラック", "p5"),
            tagged("Persona5 Original Soundtrack", ""),
        ];
        let name = "Persona5 Original Soundtrack";
        assert_eq!(arrange(&songs), [album("persona5 original soundtrack", name, &[0, 1, 2])]);
    }
}
