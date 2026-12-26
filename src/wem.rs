//! Lê as músicas do jogo (`.wem`, Wwise Vorbis) direto do arquivo, um pacote por vez.
//!
//! O áudio é Vorbis comum: o Wwise só tira do cabeçalho as tabelas, que ficam em
//! `assets/wwise-codebooks.bin`, e alguns bits do começo de cada pacote. Aqui eles
//! voltam para o lugar e o pacote segue para o decodificador, sem conversão.
//! Baseado no ww2ogg (`assets/ww2ogg-LICENSE.txt`).

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    num::NonZero,
    path::Path,
    time::Duration,
};

use rodio::{ChannelCount, SampleRate, Source};
use symphonia_codec_vorbis::VorbisDecoder;
use symphonia_core::{
    audio::SampleBuffer,
    codecs::{CODEC_TYPE_VORBIS, CodecParameters, Decoder, DecoderOptions},
    formats::Packet,
};

static CODEBOOKS: &[u8] = include_bytes!("../assets/wwise-codebooks.bin");

type Result<T> = std::result::Result<T, String>;

/// Lê e escreve campos de poucos bits, do menos para o mais significativo.
struct BitsIn<'a> {
    data: &'a [u8],
    at: usize,
}

impl BitsIn<'_> {
    fn get(&mut self, bits: u32) -> Result<u32> {
        let mut value = 0;
        for i in 0..bits {
            let byte = *self.data.get(self.at / 8).ok_or("cabeçalho incompleto")?;
            value |= u32::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Ok(value)
    }

    /// Passa um campo adiante sem mudar.
    fn copy(&mut self, out: &mut BitsOut, bits: u32) -> Result<u32> {
        let value = self.get(bits)?;
        out.put(value, bits);
        Ok(value)
    }
}

#[derive(Default)]
struct BitsOut {
    data: Vec<u8>,
    at: usize,
}

impl BitsOut {
    fn put(&mut self, value: u32, bits: u32) {
        for i in 0..bits {
            if self.at % 8 == 0 {
                self.data.push(0);
            }
            if let Some(last) = self.data.last_mut() {
                *last |= ((value >> i & 1) as u8) << (self.at % 8);
            }
            self.at += 1;
        }
    }

    /// Começo de um cabeçalho do Vorbis.
    fn header(&mut self, kind: u8) {
        self.put(kind.into(), 8);
        for &letter in b"vorbis" {
            self.put(letter.into(), 8);
        }
    }
}

/// Bits necessários para guardar o valor.
fn width(value: u32) -> u32 {
    32 - value.leading_zeros()
}

/// Escreve por extenso a tabela que o arquivo cita só pelo número.
fn codebook(id: usize, out: &mut BitsOut) -> Result<()> {
    let number = |at: usize| {
        let bytes = CODEBOOKS.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    let table = || {
        let index = number(CODEBOOKS.len() - 4)? + id * 4;
        // O último número é o endereço do índice, não uma tabela.
        CODEBOOKS.get(number(index)?..number(index + 4)?)
    };
    let data = table().ok_or_else(|| format!("tabela {id} desconhecida"))?;
    let mut bits = BitsIn { data, at: 0 };
    let (dimensions, entries) = (bits.get(4)?, bits.get(14)?);
    if dimensions == 0 {
        return Err(format!("tabela {id} inválida"));
    }
    out.put(0x564342, 24);
    out.put(dimensions, 16);
    out.put(entries, 24);
    if bits.copy(out, 1)? == 1 {
        bits.copy(out, 5)?;
        let mut entry = 0;
        while entry < entries {
            entry += bits.copy(out, width(entries - entry))?;
        }
    } else {
        let length = bits.get(3)?;
        let sparse = bits.copy(out, 1)? == 1;
        for _ in 0..entries {
            if !sparse || bits.copy(out, 1)? == 1 {
                out.put(bits.get(length)?, 5);
            }
        }
    }
    let lookup = bits.get(1)?;
    out.put(lookup, 4);
    if lookup == 1 {
        bits.copy(out, 32)?;
        bits.copy(out, 32)?;
        let size = bits.copy(out, 4)? + 1;
        bits.copy(out, 1)?;
        let mut values = 1u64;
        while (values + 1).checked_pow(dimensions).is_some_and(|n| n <= entries.into()) {
            values += 1;
        }
        for _ in 0..values {
            bits.copy(out, size)?;
        }
    }
    if bits.at / 8 + 1 != data.len() {
        return Err(format!("tabela {id} inválida"));
    }
    Ok(())
}

/// Refaz o cabeçalho de configuração. Devolve quais modos usam o bloco longo.
fn setup(data: &[u8], channels: u32, out: &mut BitsOut) -> Result<Vec<bool>> {
    let mut bits = BitsIn { data, at: 0 };
    for _ in 0..=bits.copy(out, 8)? {
        codebook(bits.get(10)? as usize, out)?;
    }
    out.put(0, 6 + 16);

    // Floors, sempre do tipo 1.
    for _ in 0..=bits.copy(out, 6)? {
        out.put(1, 16);
        let mut partitions = Vec::new();
        for _ in 0..bits.copy(out, 5)? {
            partitions.push(bits.copy(out, 4)? as usize);
        }
        let mut dimensions = Vec::new();
        for _ in 0..=partitions.iter().copied().max().unwrap_or(0) {
            dimensions.push(bits.copy(out, 3)? + 1);
            let subclasses = bits.copy(out, 2)?;
            if subclasses > 0 {
                bits.copy(out, 8)?;
            }
            for _ in 0..1 << subclasses {
                bits.copy(out, 8)?;
            }
        }
        bits.copy(out, 2)?;
        let range = bits.copy(out, 4)?;
        for partition in partitions {
            for _ in 0..dimensions[partition] {
                bits.copy(out, range)?;
            }
        }
    }

    // Residues.
    for _ in 0..=bits.copy(out, 6)? {
        out.put(bits.get(2)?, 16);
        for _ in 0..3 {
            bits.copy(out, 24)?;
        }
        let classes = bits.copy(out, 6)? + 1;
        bits.copy(out, 8)?;
        let mut books = 0;
        for _ in 0..classes {
            books += bits.copy(out, 3)?.count_ones();
            if bits.copy(out, 1)? == 1 {
                books += bits.copy(out, 5)?.count_ones();
            }
        }
        for _ in 0..books {
            bits.copy(out, 8)?;
        }
    }

    // Mappings.
    for _ in 0..=bits.copy(out, 6)? {
        out.put(0, 16);
        let submaps = if bits.copy(out, 1)? == 1 { bits.copy(out, 4)? + 1 } else { 1 };
        if bits.copy(out, 1)? == 1 {
            for _ in 0..=bits.copy(out, 8)? {
                bits.copy(out, 2 * width(channels - 1))?;
            }
        }
        bits.copy(out, 2)?;
        if submaps > 1 {
            for _ in 0..channels {
                bits.copy(out, 4)?;
            }
        }
        for _ in 0..submaps {
            bits.copy(out, 24)?;
        }
    }

    // Modos.
    let mut long = Vec::new();
    for _ in 0..=bits.copy(out, 6)? {
        long.push(bits.copy(out, 1)? == 1);
        out.put(0, 32);
        bits.copy(out, 8)?;
    }
    out.put(1, 1);
    if bits.at.div_ceil(8) != data.len() {
        return Err("cabeçalho desconhecido".into());
    }
    Ok(long)
}

/// Devolve ao pacote o bit do tipo e, nos blocos longos, os dois da janela vizinha.
/// O decodificador não usa estes dois, então ficam zerados.
fn restore(raw: &[u8], long: &[bool]) -> Result<Vec<u8>> {
    let mode_bits = width(long.len() as u32 - 1);
    let first = u32::from(raw[0]);
    let mode = first & ((1 << mode_bits) - 1);
    let extra = if *long.get(mode as usize).ok_or("pacote inválido")? { 3 } else { 1 };
    let mut out = Vec::with_capacity(raw.len() + 1);
    let mut pending = mode << 1 | first >> mode_bits << (mode_bits + extra);
    for &byte in &raw[1..] {
        out.push(pending as u8);
        pending = pending >> 8 | u32::from(byte) << extra;
    }
    out.extend([pending as u8, (pending >> 8) as u8]);
    Ok(out)
}

/// O que dá para saber sem decodificar.
pub struct Header {
    /// Nome que o jogo guarda dentro do arquivo.
    pub label: String,
    pub length: Duration,
    format: Vec<u8>,
    /// Onde o áudio começa e o tamanho dele.
    data: (u64, u64),
    channels: u16,
    rate: u32,
    frames: u32,
}

impl Header {
    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        Self::from(&mut BufReader::with_capacity(2048, file))
    }

    fn from(file: &mut BufReader<File>) -> Result<Self> {
        let fail = |e: std::io::Error| e.to_string();
        let size = file.get_ref().metadata().map_err(fail)?.len();
        let mut riff = [0; 12];
        file.read_exact(&mut riff).map_err(fail)?;
        if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
            return Err("não é um áudio do jogo".into());
        }
        let (mut format, mut label, mut at) = (Vec::new(), String::new(), 12);
        let data = loop {
            let mut head = [0; 8];
            file.read_exact(&mut head).map_err(fail)?;
            at += 8;
            let [a, b, c, d] = [head[4], head[5], head[6], head[7]];
            let length = u64::from(u32::from_le_bytes([a, b, c, d]));
            if at + length > size {
                return Err("arquivo incompleto".into());
            }
            if &head[..4] == b"data" {
                break (at, length);
            }
            let mut chunk = vec![0; length as usize];
            file.read_exact(&mut chunk).map_err(fail)?;
            match &head[..4] {
                b"fmt " => format = chunk,
                b"LIST" => label = read_label(&chunk).unwrap_or_default(),
                _ => {}
            }
            at += length;
        };
        // 0xFFFF é o Vorbis do Wwise; com 0x42 bytes, os dados dele vêm junto.
        if format.len() != 0x42 || format[..2] != [0xff, 0xff] {
            return Err("formato de áudio desconhecido".into());
        }
        let channels = u16::from_le_bytes([format[2], format[3]]);
        let (rate, frames) = (u32_at(&format, 4), u32_at(&format, 0x18));
        if !(1..=2).contains(&channels) || rate == 0 {
            return Err("formato de áudio desconhecido".into());
        }
        let length = Duration::from_secs_f64(f64::from(frames) / f64::from(rate));
        Ok(Self { label, length, format, data, channels, rate, frames })
    }
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// O nome fica numa etiqueta: "labl", tamanho, número e o texto até um zero.
fn read_label(list: &[u8]) -> Option<String> {
    let label = &list[list.windows(4).position(|w| w == b"labl")?..];
    let size = u32_at(label.get(..8)?, 4) as usize;
    let text = label.get(12..(8 + size).min(label.len()))?;
    let text = text.split(|&b| b == 0).next()?;
    Some(String::from_utf8_lossy(text).trim().to_owned())
}

/// Uma música do jogo pronta para tocar.
pub struct Wem {
    file: BufReader<File>,
    /// Bytes de áudio que faltam no arquivo.
    left: u64,
    decoder: VorbisDecoder,
    long: Vec<bool>,
    raw: Vec<u8>,
    samples: Option<SampleBuffer<f32>>,
    at: usize,
    /// Amostras que faltam: o último pacote traz uma sobra, que não toca.
    remaining: u64,
    channels: ChannelCount,
    rate: SampleRate,
    length: Duration,
}

impl Wem {
    pub fn open(path: &Path) -> Result<Self> {
        const VORBIS: usize = 0x18;
        let fail = |e: std::io::Error| e.to_string();
        let file = File::open(path).map_err(fail)?;
        let mut file = BufReader::with_capacity(32 * 1024, file);
        let header = Header::from(&mut file)?;
        let (start, size) = header.data;
        let format = &header.format;
        if matches!(u32_at(format, VORBIS + 4), 0x4a | 0x4b | 0x69 | 0x70) {
            return Err("formato de áudio antigo".into());
        }
        let setup_at = u64::from(u32_at(format, VORBIS + 0x10));
        let audio_at = u64::from(u32_at(format, VORBIS + 0x14));
        if audio_at > size || setup_at + 2 > audio_at {
            return Err("cabeçalho inválido".into());
        }
        file.seek(SeekFrom::Start(start + setup_at)).map_err(fail)?;
        let mut packet = vec![0; (audio_at - setup_at) as usize];
        file.read_exact(&mut packet).map_err(fail)?;
        if usize::from(u16::from_le_bytes([packet[0], packet[1]])) != packet.len() - 2 {
            return Err("cabeçalho inválido".into());
        }

        let mut out = BitsOut::default();
        out.header(1);
        out.put(0, 32);
        out.put(header.channels.into(), 8);
        out.put(header.rate, 32);
        // As três taxas de bits são só informativas.
        for _ in 0..3 {
            out.put(0, 32);
        }
        out.put(format[VORBIS + 0x28].into(), 4);
        out.put(format[VORBIS + 0x29].into(), 4);
        out.put(1, 8);
        out.header(5);
        let long = setup(&packet[2..], header.channels.into(), &mut out)?;

        let mut params = CodecParameters::new();
        params
            .for_codec(CODEC_TYPE_VORBIS)
            .with_sample_rate(header.rate)
            .with_extra_data(out.data.into());
        let decoder = VorbisDecoder::try_new(&params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            left: size - audio_at,
            decoder,
            long,
            raw: Vec::new(),
            samples: None,
            at: 0,
            remaining: u64::from(header.frames) * u64::from(header.channels),
            channels: NonZero::new(header.channels).ok_or("sem canais")?,
            rate: NonZero::new(header.rate).ok_or("sem taxa")?,
            length: header.length,
        })
    }

    /// Decodifica o próximo pacote. `false` no fim do arquivo.
    fn decode(&mut self) -> Result<bool> {
        if self.left < 2 {
            return Ok(false);
        }
        let mut size = [0; 2];
        self.file.read_exact(&mut size).map_err(|e| e.to_string())?;
        let size = u16::from_le_bytes(size);
        self.left = self.left.checked_sub(2 + u64::from(size)).ok_or("pacote incompleto")?;
        self.raw.resize(size.into(), 0);
        self.file.read_exact(&mut self.raw).map_err(|e| e.to_string())?;
        if size == 0 {
            return Ok(true);
        }
        let packet = Packet::new_from_boxed_slice(0, 0, 0, restore(&self.raw, &self.long)?.into());
        let decoded = self.decoder.decode(&packet).map_err(|e| e.to_string())?;
        self.samples
            .get_or_insert_with(|| SampleBuffer::new(decoded.capacity() as u64, *decoded.spec()))
            .copy_interleaved_ref(decoded);
        self.at = 0;
        Ok(true)
    }

    fn sample(&mut self) -> Result<Option<f32>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        loop {
            let ready = self.samples.as_ref().and_then(|s| s.samples().get(self.at));
            if let Some(&sample) = ready {
                self.at += 1;
                self.remaining -= 1;
                return Ok(Some(sample));
            }
            if !self.decode()? {
                return Ok(None);
            }
        }
    }
}

impl Iterator for Wem {
    type Item = f32;

    /// Um trecho estragado encerra a música, e a próxima entra.
    fn next(&mut self) -> Option<f32> {
        self.sample().unwrap_or_else(|_| {
            self.remaining = 0;
            None
        })
    }
}

impl Source for Wem {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(self.length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_codebook_expands() {
        for id in 0..597 {
            codebook(id, &mut BitsOut::default()).unwrap();
        }
        assert!(codebook(100_000, &mut BitsOut::default()).is_err());
    }

    #[test]
    fn puts_the_removed_bits_back() {
        // Dois modos: o 0 é curto e ganha 1 bit; o 1 é longo e ganha 3.
        let long = [false, true];
        let bits = |data: &[u8]| -> Vec<u32> {
            let mut bits = BitsIn { data, at: 0 };
            (0..data.len() * 8).map(|_| bits.get(1).unwrap()).collect()
        };
        let raw = [0b1011_0110, 0b0101_1101, 0xff];
        let (before, after) = (bits(&raw), bits(&restore(&raw, &long).unwrap()));
        assert_eq!(after[..2], [0, 0]);
        assert_eq!(after[2..25], before[1..]);
        let raw = [0b1011_0111, 0b0101_1101, 0xff];
        let (before, after) = (bits(&raw), bits(&restore(&raw, &long).unwrap()));
        assert_eq!(after[..4], [0, 1, 0, 0]);
        assert_eq!(after[4..27], before[1..]);
    }

    #[test]
    fn broken_files_are_errors_not_crashes() {
        let file = std::env::temp_dir().join(format!("rocket-music-{}.wem", std::process::id()));
        let mut wem = b"RIFF\0\0\0\0WAVEfmt \x42\0\0\0".to_vec();
        let mut format = vec![0u8; 0x42];
        format[..8].copy_from_slice(&[0xff, 0xff, 2, 0, 0x44, 0xac, 0, 0]);
        format[0x18 + 0x14] = 4;
        wem.extend(format);
        wem.extend(b"data\x08\0\0\0\x02\0\xff\xff\x05\0\x01\x01");
        for size in 0..=wem.len() {
            std::fs::write(&file, &wem[..size]).unwrap();
            assert!(Wem::open(&file).is_err(), "{size}");
        }
        std::fs::remove_file(file).unwrap();
    }
}
