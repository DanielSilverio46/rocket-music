//! Álbuns e capas das músicas do Rocket League, lidos dos pacotes do próprio jogo.
//!
//! O cabeçalho dos `.upk` é criptografado e não é lido. O conteúdo vem em blocos zlib
//! comuns, e é deles que saem as imagens e, no `TAGame.upk`, o álbum de cada música.
//! Uma atualização do jogo pode mudar esse formato: aí as músicas voltam a aparecer
//! sem álbum e sem capa.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use image::RgbaImage;
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

use crate::game_songs::spaced;

const MAGIC: [u8; 4] = [0xc1, 0x83, 0x2a, 0x9e];
/// Os blocos do jogo têm 128 KiB; o limite evita que um arquivo estranho encha a memória.
const BLOCK_LIMIT: usize = 1 << 20;
const BLOCKS_LIMIT: usize = 256;
/// Lado das capas, sempre quadradas.
const SIDE: u32 = 256;

/// Nomes melhores para os álbuns que o app descobre com um nome de arquivo, pelo nome
/// que o jogo dá a eles depois de "Album_Anthem_". Um álbum novo aparece com o nome do
/// jogo até entrar aqui.
const NAMES: &[(&str, &str)] = &[
    ("2ts_Vol1", "2ts"),
    ("AL3JANDRO_HHM2021", "AL3JANDRO"),
    ("HipHopClassicsVol1", "Hip-Hop Classics Vol. 1"),
    ("JulieB_Vol1", "Julie Buchanan"),
    ("KevinRiepl_Vol1", "Voltaic Valley"),
    ("MC_10YrAnn", "Monstercat 10 Anos"),
    ("Monstercat_RL_SS", "Monstercat x Rocket League"),
    ("PhillBoucher_Vol1", "Catharsis"),
    ("Pride2021", "Pride 2021"),
    ("Pride2022", "Pride 2022"),
    ("ProjectClyde", "Remix Player Anthems"),
    ("RadioClassics_Rewind", "Radio Classics Vol. 2"),
    ("RadioClassics_Vol1", "Radio Classics Vol. 1"),
    ("RadioClassics_Vol3", "Radio Classics Vol. 3"),
    ("RL_OST_Vol1", "Rocket League OST Vol. 1"),
    ("RL_OST_Vol2", "Rocket League OST Vol. 2"),
    ("RP8", "Rocket Pass 8"),
    ("S5_Feature", "Season 5"),
    ("Stainless", "Metallica"),
    ("Tonga_Vol1", "Tonga"),
    ("Trap", "Transformers"),
    ("WHM2022", "Behind the Scenes"),
];

/// O que não dá para descobrir pelos dados do jogo: o número do álbum, o nome que aparece
/// na lista e o pacote da capa. Só vale quando [`Records::resolve`] não acha o álbum.
const ALBUMS: &[(u32, &str, &str)] = &[
    (87470, "Do These Stories Make Me Human?", "Album_Anthem_AL3JANDRO_DoTheseStoriesMakeMeHuman"),
    (87473, "Fiesta Latina 2022", "Album_Anthem_Fiesta_Latina2022"),
    (87474, "Frosty Fest 2022", ""),
    (87475, "Frosty Fest 2024", ""),
    (87476, "Haunted Hallows", ""),
    (87479, "Madness", "Album_Anthem_Madness"),
    (87480, "Monstercat 2024", "Album_Anthem_MonstercatGeneral"),
    (87484, "Neon Nights 2023", "Album_Anthem_NeonNights_2023_ftCochise"),
    (87497, "Throttle Deluxe EP", "Album_Anthem_Throttle_DeluxeEP"),
    (87500, "BHM 2022", "MX_Album_BHM2022"),
    (87504, "Esports", ""),
    (87505, "Velozes e Furiosos", ""),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Art {
    /// Vazio se o jogo não diz.
    pub album: String,
    /// A capa da própria música.
    pub cover: Option<PathBuf>,
    pub album_cover: Option<PathBuf>,
}

/// Nome em minúsculas de cada capa de álbum, o nome original e o arquivo.
type Images = HashMap<String, (String, PathBuf)>;

#[derive(Default)]
pub struct Catalog {
    albums: HashMap<String, (String, Option<PathBuf>)>,
    covers: HashMap<String, PathBuf>,
}

impl Catalog {
    /// Lê a pasta `CookedPCConsole`. O que faltar só fica sem álbum ou sem capa.
    pub fn read(dir: &Path) -> Self {
        let mut catalog = Self::default();
        // As capas de álbum, pelo nome em minúsculas: o jogo não repete as maiúsculas.
        let mut images = HashMap::new();
        for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let Some(name) = name.strip_suffix("_T_SF.upk") else {
                continue;
            };
            if let Some(song) = name.strip_prefix("Anthem_") {
                catalog.covers.insert(key(song), path);
            } else {
                images.insert(name.to_ascii_lowercase(), (name.to_owned(), path));
            }
        }
        if let Ok(data) = fs::read(dir.join("TAGame.upk")) {
            catalog.albums = Records::read(chunks(&data)).resolve(&images);
        }
        catalog
    }

    /// `label` é o nome que o `.wem` guarda.
    pub fn art(&self, label: &str) -> Art {
        let key = key(label);
        let (album, album_cover) = self
            .albums
            .get(&key)
            .or_else(|| self.numbered(label))
            .cloned()
            .unwrap_or_default();
        let cover = self.covers.get(&key).cloned();
        Art { album, cover, album_cover }
    }

    /// "02_AngelWings" não diz o artista: vale a única música que termina com o título.
    fn numbered(&self, label: &str) -> Option<&(String, Option<PathBuf>)> {
        let (number, title) = label.split_once('_')?;
        if !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let title = key(title);
        let mut found = self.albums.iter().filter(|(name, _)| name.ends_with(&title));
        let (_, album) = found.next()?;
        found.next().is_none().then_some(album)
    }
}

/// O mesmo nome escrito no áudio, nos dados do jogo e nos arquivos de capa.
fn key(label: &str) -> String {
    let mut name = label.to_ascii_lowercase();
    for mark in ["_rledit", "_rled", "_finalmix", "_48khz24bit"] {
        name = name.replace(mark, "");
    }
    let name = name.strip_prefix("mx_").unwrap_or(&name);
    let name = name.strip_prefix("anthem_").unwrap_or(name);
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Descomprime, em ordem, cada parte comprimida de um pacote.
fn chunks(data: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        while let Some(found) = data.get(at..)?.windows(4).position(|w| w == MAGIC) {
            let start = at + found;
            at = start + 4;
            if let Some(out) = chunk(data, start) {
                return Some(out);
            }
        }
        None
    })
}

/// Marca, tamanho do bloco, totais comprimido e aberto, os tamanhos de cada bloco e eles.
fn chunk(data: &[u8], start: usize) -> Option<Vec<u8>> {
    let total = number(data, start + 12)? as usize;
    let mut at = start + 16;
    let (mut blocks, mut listed) = (Vec::new(), 0);
    while listed < total {
        let (packed, open) = (number(data, at)? as usize, number(data, at + 4)? as usize);
        if open == 0 || open > BLOCK_LIMIT || blocks.len() == BLOCKS_LIMIT {
            return None;
        }
        blocks.push((packed, open));
        listed += open;
        at += 8;
    }
    let mut out = Vec::new();
    for (packed, open) in blocks {
        let block = data.get(at..at.checked_add(packed)?)?;
        out.extend(decompress_to_vec_zlib_with_limit(block, open).ok()?);
        at += packed;
    }
    Some(out)
}

/// Os textos "pacote.nome" de músicas e álbuns, cada um com o tamanho escrito antes dele.
fn paths(data: &[u8]) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut start = 0;
    for (end, &byte) in data.iter().enumerate() {
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' {
            continue;
        }
        let text = &data[start..end];
        let sized = byte == 0
            && start >= 4
            && number(data, start - 4) == Some(text.len() as u32 + 1);
        if sized && let Ok(text) = std::str::from_utf8(text) {
            let lower = text.to_ascii_lowercase();
            let anthem = lower.contains('.') && lower.contains("anthem_");
            if lower.starts_with("mx_ost_") || anthem {
                found.push((start, text));
            }
        }
        start = end + 1;
    }
    found
}

/// Os álbuns da trilha dos menus, que vêm no nome do pacote do som.
fn soundtrack(package: &str) -> Option<String> {
    let package = package.to_ascii_lowercase();
    let volume = package.strip_prefix("mx_ost_monstercat_")?.split('.').next()?;
    match volume {
        "rl_ss" => Some("Monstercat x Rocket League".to_owned()),
        "radsum" => Some("Monstercat Radical Summer".to_owned()),
        _ => match volume.strip_prefix("vol")?.parse::<u32>().ok()? {
            year @ 2000.. => Some(format!("Monstercat {year}")),
            volume => Some(format!("Monstercat Vol. {volume}")),
        },
    }
}

/// O número do álbum: o segundo inteiro de quatro bytes depois do texto da música.
fn album_number(data: &[u8]) -> Option<u32> {
    let mut integers = data.windows(12).filter(|w| w[..8] == [4, 0, 0, 0, 0, 0, 0, 0]);
    number(integers.nth(1)?, 8)
}

/// Uma música como o jogo a vende.
struct Anthem {
    key: String,
    package: String,
    album: u32,
}

/// O que o `TAGame.upk` diz sobre músicas e álbuns.
#[derive(Default)]
struct Records {
    anthems: Vec<Anthem>,
    /// Pacote e nome de cada álbum à venda.
    albums: Vec<(String, String)>,
    /// Músicas da trilha dos menus e o álbum de cada uma.
    menu: HashMap<String, String>,
}

impl Records {
    fn read(chunks: impl Iterator<Item = Vec<u8>>) -> Self {
        /// O que uma música ocupa depois do texto, e o que se guarda de um bloco para o outro.
        const AFTER: usize = 200;
        const CARRY: usize = 4096;
        let mut records = Self::default();
        let mut seen = HashSet::new();
        let mut data = Vec::new();
        for chunk in chunks {
            data.drain(..data.len().saturating_sub(CARRY));
            data.extend(chunk);
            let found = paths(&data);
            for (i, &(at, path)) in found.iter().enumerate() {
                let Some((package, name)) = path.rsplit_once('.') else {
                    continue;
                };
                let package = package.to_ascii_lowercase();
                if let Some(album) = soundtrack(&package) {
                    records.menu.insert(key(name), album);
                } else if name.to_ascii_lowercase().starts_with("album_anthem_") {
                    if seen.insert(path.to_ascii_lowercase()) {
                        records.albums.push((package, name.to_owned()));
                    }
                } else {
                    let start = at + path.len();
                    let next = found.get(i + 1).map_or(data.len(), |n| n.0);
                    let end = next.min(start + AFTER);
                    let key = key(name);
                    if let Some(album) = album_number(&data[start..end])
                        && seen.insert(key.clone())
                    {
                        records.anthems.push(Anthem { key, package, album });
                    }
                }
            }
        }
        records
    }

    /// De cada música, pelo nome, o álbum e a capa dele. O álbum de um número sai, nesta
    /// ordem, do pacote em que as músicas estão, do nome delas ou da lista [`ALBUMS`].
    fn resolve(self, images: &Images) -> HashMap<String, (String, Option<PathBuf>)> {
        let mut groups: BTreeMap<u32, Vec<&Anthem>> = BTreeMap::new();
        for anthem in &self.anthems {
            groups.entry(anthem.album).or_default().push(anthem);
        }
        // "album_anthem_kevinriepl_vol1" também vale como "kevinriepl", se nenhum outro
        // álbum ficar com o mesmo nome curto.
        let stems: Vec<(String, String)> = self
            .albums
            .iter()
            .map(|(_, name)| {
                let full = key(&name.to_ascii_lowercase().replace("album_anthem_", ""));
                let short = full.trim_end_matches("deluxeep");
                let short = short.trim_end_matches(|c: char| c.is_ascii_digit());
                let short = short.strip_suffix("vol").unwrap_or(&full).to_owned();
                (full, short)
            })
            .collect();
        let named = |group: &[&Anthem], stem: &str| {
            group.iter().filter(|a| a.key.starts_with(stem)).count() * 2 > group.len()
        };

        let mut found = HashMap::new();
        for (&id, group) in &groups {
            let by_package = self.albums.iter().position(|(package, _)| {
                package.starts_with("mx_anthems_")
                    && group.iter().filter(|a| &a.package == package).count() * 2 > group.len()
            });
            let by_name = || {
                let mut matches = (0..stems.len()).filter(|&i| {
                    let (full, short) = &stems[i];
                    let alone = stems.iter().filter(|s| &s.1 == short).count() == 1;
                    named(group, full) || (alone && named(group, short))
                });
                let only = matches.next()?;
                matches.next().is_none().then_some(only)
            };
            let album = match by_package.or_else(by_name) {
                Some(i) => Some(describe(&self.albums[i].1, images)),
                None => ALBUMS.iter().find(|a| a.0 == id).map(|&(_, name, image)| {
                    let image = images.get(&image.to_ascii_lowercase());
                    (name.to_owned(), image.map(|i| i.1.clone()))
                }),
            };
            if let Some(album) = album {
                found.insert(id, album);
            }
        }

        let menu = self.menu.into_iter().map(|(key, album)| (key, (album, None)));
        let mut songs: HashMap<_, _> = menu.collect();
        // Se a música está nos dois, vale o álbum em que o jogo a vende.
        for anthem in self.anthems {
            if let Some(album) = found.get(&anthem.album) {
                songs.insert(anthem.key, album.clone());
            }
        }
        songs
    }
}

/// O nome e a capa de um álbum, a partir do nome que o jogo dá a ele.
fn describe(asset: &str, images: &Images) -> (String, Option<PathBuf>) {
    let image = images.get(&asset.to_ascii_lowercase());
    // O arquivo da capa guarda as maiúsculas que os dados às vezes perdem.
    let asset = image.map_or(asset, |i| i.0.as_str());
    let prefix = "album_anthem_".len();
    let short = &asset[prefix.min(asset.len())..];
    let better = NAMES.iter().find(|(game, _)| game.eq_ignore_ascii_case(short));
    let name = better.map_or_else(
        || {
            let mut name = spaced(&short.replace('_', " "));
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            name
        },
        |&(_, name)| name.to_owned(),
    );
    (name, image.map(|i| i.1.clone()))
}

pub fn is_package(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "upk")
}

/// A imagem de um pacote de capa: BGRA sem compressão, depois do tamanho dela repetido.
pub fn cover(path: &Path) -> Option<RgbaImage> {
    picture(&chunks(&fs::read(path).ok()?).next()?)
}

fn picture(data: &[u8]) -> Option<RgbaImage> {
    let bytes = (SIDE * SIDE * 4) as usize;
    let mut size = (bytes as u32).to_le_bytes().repeat(2);
    let at = data.windows(8).position(|w| w == size)?;
    // Depois dos dois tamanhos vem a posição no arquivo, em oito bytes.
    let start = at + 16;
    size = data.get(start..start + bytes)?.to_vec();
    for pixel in size.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(SIDE, SIDE, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    fn package(content: &[u8]) -> Vec<u8> {
        let packed = compress_to_vec_zlib(content, 6);
        let mut out = b"cabecalho".to_vec();
        out.extend(MAGIC);
        for n in [131_072, packed.len(), content.len(), packed.len(), content.len()] {
            out.extend((n as u32).to_le_bytes());
        }
        out.extend(packed);
        out
    }

    fn record(path: &str, album: u32) -> Vec<u8> {
        let mut out = (path.len() as u32 + 1).to_le_bytes().to_vec();
        out.extend(path.as_bytes());
        out.push(0);
        for n in [7, album] {
            out.extend([0; 8]);
            out.extend([4, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(n.to_le_bytes());
        }
        out
    }

    #[test]
    fn finds_albums_by_itself_and_uses_the_list_for_the_rest() {
        let mut content = Vec::new();
        for (path, album) in [
            ("mx_anthems_rp8.Album_Anthem_RP8", 0),
            ("album_anthem_champanthems.album_anthem_champanthems", 0),
            ("mx_anthems_rp8.Anthem_House_Funky", 10),
            ("anthem_champanthems_02.anthem_champanthems_02", 11),
            ("Anthem_Zed_Fim.Anthem_Zed_Fim", 87475),
            ("mx_anthems_x.Anthem_Ana_AngelWings", 87476),
            ("MX_OST_Monstercat_Vol6.U25.Bia_Sol_RLedit", 0),
            ("Anthem_Novo.Anthem_Novo", 1),
        ] {
            content.extend(record(path, album));
        }
        let image = PathBuf::from("capa");
        let file = "Album_Anthem_ChampAnthems".to_owned();
        let images = Images::from([(file.to_ascii_lowercase(), (file, image.clone()))]);
        let records = Records::read(chunks(&package(&content)));
        let catalog = Catalog {
            albums: records.resolve(&images),
            covers: HashMap::new(),
        };
        for (label, album) in [
            ("House_Funky", "Rocket Pass 8"),
            ("Anthem_ChampAnthems_02", "Champ Anthems"),
            ("Zed_Fim_RLedit", "Frosty Fest 2024"),
            ("02_AngelWings", "Haunted Hallows"),
            ("Bia_Sol", "Monstercat Vol. 6"),
            ("Novo", ""),
        ] {
            assert_eq!(catalog.art(label).album, album, "{label}");
        }
        assert_eq!(catalog.art("ChampAnthems_02").album_cover, Some(image));
    }

    #[test]
    fn reads_the_cover_and_refuses_broken_files() {
        let bytes = (SIDE * SIDE * 4) as usize;
        let mut content = vec![9; 20];
        content.extend((bytes as u32).to_le_bytes().repeat(2));
        content.extend([0; 8]);
        content.extend([1, 2, 3, 255].repeat(bytes / 4));
        let file = package(&content[..100_000]);
        assert!(chunks(&file).next().is_some_and(|c| picture(&c).is_none()));
        let image = picture(&content).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [3, 2, 1, 255]);
        assert_eq!(chunks(&file[..40]).count(), 0);
    }
}
