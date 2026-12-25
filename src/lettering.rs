//! Letras em traço no estilo dos menus do jogo (quadradas, de cantos redondos).
//! São desenhadas aqui, então não dependem de nenhuma fonte instalada.

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2, pos2, vec2};

/// Inclinação de tudo o que é inclinado na janela: letras e placas.
pub const SLANT: f32 = 0.18;
/// Altura das maiúsculas na grade em que as letras foram desenhadas.
const CAP: f32 = 10.0;
const RADIUS: f32 = 1.7;
/// Espaço entre letras e largura do espaço em branco, na grade.
const GAP: f32 = 2.3;
const SPACE: f32 = 3.2;

#[derive(Clone, Copy)]
pub struct Style {
    /// Altura das maiúsculas, em pontos.
    pub height: f32,
    pub weight: f32,
    pub italic: bool,
}

impl Style {
    pub const fn new(height: f32, weight: f32) -> Self {
        Self {
            height,
            weight,
            italic: false,
        }
    }

    pub const fn italic(self) -> Self {
        Self { italic: true, ..self }
    }
}

/// Traços de uma letra: `x,y` com `r` nos cantos redondos, `;` entre traços.
fn strokes(c: char) -> &'static str {
    match c {
        'A' => "0,10 3.2,0 3.7,0 6.9,10;1,7 5.9,7",
        'B' => "0,4.8 5.8,4.8;0,0 5.9,0r 5.9,4.8r 5.2,4.8;5.2,4.8 6.4,4.8r 6.4,10r 0,10 0,0",
        'C' => "6.4,2.7 6.4,0r 0,0r 0,10r 6.4,10r 6.4,7.3",
        'D' => "3,0 6.6,0r 6.6,10r 0,10 0,0 3.2,0",
        'E' => "5.9,0 0,0 0,10 5.9,10;0,4.9 5.2,4.9",
        'F' => "5.9,0 0,0 0,10;0,5.1 5.2,5.1",
        'G' => "6.4,2.7 6.4,0r 0,0r 0,10r 6.4,10r 6.4,5.3 3.7,5.3",
        'H' => "0,0 0,10;6.5,0 6.5,10;0,4.9 6.5,4.9",
        'I' => "0,0 0,10",
        'J' => "5.2,0 5.2,10r 0,10r 0,7.5",
        'K' => "0,0 0,10;0,5 1.8,5 6,0;1.8,5 6.3,10",
        'L' => "0,0 0,10 5.5,10",
        'M' => "0,10 0,0 .4,0 4,6.4 7.6,0 8,0 8,10",
        'N' => "0,10 0,0 .4,0 6.3,10 6.7,10 6.7,0",
        'O' => "3,0 6.6,0r 6.6,10r 0,10r 0,0r 3.2,0",
        'P' => "0,10 0,0 6.3,0r 6.3,6r 0,6",
        'Q' => "3,0 6.6,0r 6.6,10r 0,10r 0,0r 3.2,0;4.2,8 6.8,11.4",
        'R' => "0,10 0,0 6.3,0r 6.3,5.6r 0,5.6;3.6,5.6 6.6,10",
        'S' => "6.2,2.6 6.2,0r 0,0r 0,4.8r 6.4,4.8r 6.4,10r 0,10r 0,7.4",
        'T' => "0,0 6.6,0;3.3,0 3.3,10",
        'U' => "0,0 0,10r 6.6,10r 6.6,0",
        'V' => "0,0 3.2,10 3.7,10 6.9,0",
        'W' => "0,0 2.2,10 2.6,10 4.8,.6 5.2,.6 7.4,10 7.8,10 10,0",
        'X' => "0,0 6.6,10;6.6,0 0,10",
        'Y' => "0,0 3.3,5.4 6.6,0;3.3,5.4 3.3,10",
        'Z' => "0,0 6.4,0 6.4,.4 0,9.6 0,10 6.4,10",
        '0' => "3,0 6.4,0r 6.4,10r 0,10r 0,0r 3.2,0;4.7,2.9 1.7,7.1",
        '1' => "0,1.8 2.3,0 2.3,10",
        '2' => "0,2.6 0,0r 6.2,0r 6.2,4.6 0,9.4 0,10 6.4,10",
        '3' => "0,2.4 0,0r 6,0r 6,4.8r 2,4.8;4,4.8 6.3,4.8r 6.3,10r 0,10r 0,7.6",
        '4' => "4.9,10 4.9,0 4.5,0 0,7 0,7.5 6.5,7.5",
        '5' => "6,0 .3,0 .1,4.3 6.3,4.3r 6.3,10r 0,10r 0,7.6",
        '6' => "6,2.2 6,0r 0,0r 0,10r 6.3,10r 6.3,4.6r 0,4.6",
        '7' => "0,0 6.3,0 2.2,10",
        '8' => "3,0 6,0r 6,4.8r .3,4.8r .3,0r 3.2,0;3,4.8 6.3,4.8r 6.3,10r 0,10r 0,4.8r 3.2,4.8",
        '9' => "6.3,5.4 0,5.4r 0,0r 6.3,0r 6.3,10r .3,10r .3,7.8",
        '.' => "0,9.4 0,10",
        ':' => "0,3 0,3.7;0,8 0,8.7",
        '-' => "0,5.2 3.4,5.2",
        '/' => "0,11 4,-1",
        '%' => "0,10 6.6,0;0,0 2.4,0 2.4,3.2 0,3.2 0,0;4.4,6.8 6.8,6.8 6.8,10 4.4,10 4.4,6.8",
        _ => "",
    }
}

/// Letra sem acento, e o acento dela com largura própria.
fn split(c: char) -> (char, &'static str, f32) {
    let acute = ("0,-1.7 1.5,-3.3", 1.5);
    let tilde = ("0,-1.7 .3,-2.7 1.5,-2.7 2.5,-2 3.6,-2 4,-3", 4.0);
    let hat = ("0,-1.7 1.6,-3.2 3.2,-1.7", 3.2);
    let (base, (mark, width)) = match c {
        'Á' => ('A', acute),
        'É' => ('E', acute),
        'Í' => ('I', acute),
        'Ó' => ('O', acute),
        'Ú' => ('U', acute),
        'Ã' => ('A', tilde),
        'Õ' => ('O', tilde),
        'Â' => ('A', hat),
        'Ê' => ('E', hat),
        'Ô' => ('O', hat),
        'Ç' => ('C', ("1.1,10 .8,11.2 2,11.2 2,12.8 0,12.8", 2.0)),
        other => (other, ("", 0.0)),
    };
    (base, mark, width)
}

fn points(stroke: &str) -> impl Iterator<Item = (Vec2, bool)> {
    stroke.split(' ').filter_map(|p| {
        let (x, y) = p.trim_end_matches('r').split_once(',')?;
        Some((vec2(x.parse().ok()?, y.parse().ok()?), p.ends_with('r')))
    })
}

fn glyph_width(c: char) -> f32 {
    if c == ' ' {
        return SPACE;
    }
    strokes(split(c).0)
        .split(';')
        .flat_map(points)
        .map(|(p, _)| p.x)
        .fold(0.0, f32::max)
}

/// Troca os cantos marcados por um arco.
fn rounded(stroke: &str) -> Vec<Vec2> {
    let corners: Vec<(Vec2, bool)> = points(stroke).collect();
    let mut path = Vec::new();
    for (i, &(at, round)) in corners.iter().enumerate() {
        if !round || i == 0 || i + 1 == corners.len() {
            path.push(at);
            continue;
        }
        let (before, after) = (corners[i - 1].0 - at, corners[i + 1].0 - at);
        let radius = RADIUS.min(before.length() / 2.0).min(after.length() / 2.0);
        let (before, after) = (before.normalized() * radius, after.normalized() * radius);
        for step in 0..=5 {
            let angle = FRAC_PI_2 * step as f32 / 5.0;
            path.push(at + before * (1.0 - angle.sin()) + after * (1.0 - angle.cos()));
        }
    }
    path
}

pub fn width(text: &str, style: Style) -> f32 {
    let letters = text.chars().map(|c| glyph_width(c) + GAP).sum::<f32>() - GAP;
    letters.max(0.0) * style.height / CAP
}

/// Escreve com `left` na lateral e no meio da altura das maiúsculas.
pub fn paint(painter: &Painter, left: Pos2, text: &str, style: Style, color: Color32) {
    let scale = style.height / CAP;
    let mut x = 0.0;
    for c in text.chars() {
        let (base, mark, mark_width) = split(c);
        let width = glyph_width(c);
        let draw = |source: &str, shift: f32| {
            for stroke in source.split(';').filter(|s| !s.is_empty()) {
                let path = rounded(stroke)
                    .into_iter()
                    .map(|p| {
                        let lean = if style.italic { (CAP / 2.0 - p.y) * SLANT } else { 0.0 };
                        left + vec2(x + shift + p.x + lean, p.y - CAP / 2.0) * scale
                    })
                    .collect();
                painter.add(Shape::line(path, Stroke::new(style.weight, color)));
            }
        };
        draw(strokes(base), 0.0);
        draw(mark, (width - mark_width) / 2.0);
        x += width + GAP;
    }
}

pub fn paint_centered(painter: &Painter, center: Pos2, text: &str, style: Style, color: Color32) {
    let left = pos2(center.x - width(text, style) / 2.0, center.y);
    paint(painter, left, text, style, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_character_has_a_drawing() {
        // Todo texto fixo da janela passa por aqui em maiúsculas.
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ÁÉÍÓÚÃÕÂÊÔÇ.:-/%".chars() {
            let (base, _, _) = split(c);
            assert!(!strokes(base).is_empty(), "falta desenhar {c}");
            for stroke in strokes(base).split(';') {
                assert_eq!(points(stroke).count(), stroke.split(' ').count(), "{c}");
            }
        }
    }
}
