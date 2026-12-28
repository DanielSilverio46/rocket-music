//! Peças da janela, com a linguagem dos menus do Rocket League: placas pretas
//! inclinadas, a escolhida acesa em branco-gelo e o laranja só para o que toca ou é gol.

use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicBool, Ordering},
};

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Id, LayerId, Mesh, Order, Painter, Pos2, Rect, Response, Role, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureId, Ui, Vec2, WidgetInfo, emath::easing,
    epaint::Vertex, pos2, text::LayoutJob, text::TextWrapping, vec2,
};

use crate::{
    beat::Level,
    lettering::{self, SLANT, Style},
};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const ICE: Color32 = rgb(207, 243, 255);
pub const LABEL: Color32 = rgb(194, 210, 232);
pub const BLUE_TEXT: Color32 = rgb(99, 190, 255);
pub const GOLD: Color32 = rgb(255, 214, 122);
pub const ORANGE: Color32 = rgb(255, 138, 31);
const INK: Color32 = rgb(5, 8, 15);
/// Texto sobre as peças acesas.
const DARK_TEXT: Color32 = rgb(10, 82, 124);
const EDGE: Color32 = rgb(74, 146, 187);
const STEEL: Color32 = rgb(82, 138, 170);

/// Família registrada em `ui::fonts`.
pub const TITLE: &str = "jost";
/// Letras desenhadas dos botões e do menu.
const BUTTON: Style = Style::new(12.5, 1.7);
const MENU: Style = Style::new(15.0, 1.9);
const DETAIL: Style = Style::new(9.0, 1.3);
pub const BUTTON_HEIGHT: f32 = 36.0;
/// Margem esquerda do nome do app, do menu e da faixa de baixo.
pub const MARGIN: f32 = 26.0;

/// Falso quando o sistema está com as animações desligadas.
pub static MOTION: AtomicBool = AtomicBool::new(true);

/// Duração de uma animação, ou zero sem animações.
pub fn secs(time: f32) -> f32 {
    if MOTION.load(Ordering::Relaxed) { time } else { 0.0 }
}

type Stops<'a> = &'a [(f32, Color32)];
const BLUE_FACE: Stops = &[(0.0, rgb(24, 66, 104)), (0.5, rgb(27, 76, 118)), (1.0, rgb(40, 112, 170))];
const EMBER_FACE: Stops = &[(0.0, rgb(110, 44, 10)), (0.5, rgb(150, 62, 12)), (1.0, rgb(214, 98, 20))];
/// A brasa no alto da batida, no álbum que está tocando.
const LIT_EMBER: Stops = &[(0.0, rgb(164, 66, 12)), (0.5, rgb(214, 92, 14)), (1.0, rgb(255, 150, 40))];
const LIT: Stops = &[(0.0, rgb(176, 232, 253)), (0.45, rgb(203, 243, 255)), (1.0, rgb(254, 255, 255))];
/// Campo azul que desce até a brasa, como na tela de torneios do jogo.
const FIELD: Stops = &[
    (0.0, rgb(29, 86, 168)),
    (0.3, rgb(20, 58, 122)),
    (0.62, rgb(13, 27, 62)),
    (0.84, rgb(17, 14, 30)),
    (1.0, rgb(78, 27, 14)),
];
/// O mesmo campo do lado laranja, durante a música de gol.
const GOAL_FIELD: Stops = &[
    (0.0, rgb(214, 96, 18)),
    (0.3, rgb(164, 62, 14)),
    (0.62, rgb(92, 32, 16)),
    (0.84, rgb(28, 13, 22)),
    (1.0, rgb(16, 48, 98)),
];

fn sample(stops: Stops, t: f32) -> Color32 {
    let next = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
    let (b, a) = (stops[next], stops[next.saturating_sub(1)]);
    let span = (b.0 - a.0).max(f32::EPSILON);
    a.1.lerp_to_gamma(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
}

/// Degradê vertical numa placa inclinada, misturando com `other` conforme `amount`.
fn gradient(painter: &Painter, rect: Rect, lean: f32, stops: Stops, other: Stops, amount: f32) {
    const ROWS: u32 = 12;
    let mut mesh = Mesh::default();
    for i in 0..=ROWS {
        let t = i as f32 / ROWS as f32;
        let color = sample(stops, t).lerp_to_gamma(sample(other, t), amount);
        let y = rect.top() + rect.height() * t;
        let shift = lean * (1.0 - t);
        mesh.colored_vertex(pos2(rect.left() + shift, y), color);
        mesh.colored_vertex(pos2(rect.right() - lean + shift, y), color);
        if i > 0 {
            let v = i * 2;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v, v + 1);
        }
    }
    painter.add(mesh);
}

fn lean(rect: Rect) -> f32 {
    rect.height() * SLANT
}

/// Cantos da placa inclinada que cabe em `rect`.
fn slab(rect: Rect) -> Vec<Pos2> {
    let lean = lean(rect);
    vec![
        pos2(rect.left() + lean, rect.top()),
        rect.right_top(),
        pos2(rect.right() - lean, rect.bottom()),
        rect.left_bottom(),
    ]
}

fn fill_slab(painter: &Painter, rect: Rect, color: Color32) {
    painter.add(Shape::convex_polygon(slab(rect), color, Stroke::NONE));
}

/// Placa preta do menu principal do jogo.
pub fn ink_plate(painter: &Painter, rect: Rect, alpha: f32) {
    fill_slab(painter, rect, INK.gamma_multiply(alpha));
}

/// Placa colorida com borda; `lit` de 0 a 1 acende em branco-gelo.
fn plate(painter: &Painter, rect: Rect, face: Stops, lit: f32) {
    if lit > 0.0 {
        for (width, strength) in [(10.0, 0.10), (5.0, 0.2)] {
            let glow = rgb(90, 190, 255).gamma_multiply(strength * lit);
            painter.add(Shape::closed_line(slab(rect), Stroke::new(width, glow)));
        }
    }
    gradient(painter, rect.shrink(0.5), lean(rect), face, LIT, lit);
    let edge = sample(face, 1.0).lerp_to_gamma(Color32::WHITE, 0.22);
    let edge = edge.lerp_to_gamma(rgb(232, 252, 255), lit);
    painter.add(Shape::closed_line(slab(rect), Stroke::new(1.2, edge)));
}

/// Hexágonos da placa escolhida, mais fortes na ponta direita, como no "JOGAR".
fn hexes(painter: &Painter, rect: Rect, strength: f32) {
    const R: f32 = 13.0;
    let color = rgb(96, 196, 240);
    let end = rect.right() - lean(rect);
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    for (column, row, alpha) in [
        (0.0, 0.0, 0.42),
        (1.0, 0.5, 0.26),
        (1.0, -0.5, 0.34),
        (2.0, 1.0, 0.2),
        (2.0, 0.0, 0.1),
        (3.0, 0.5, 0.12),
        (3.0, -0.5, 0.06),
    ] {
        let center = pos2(end - 6.0 - column * R * 1.5, rect.center().y + row * R * 1.74);
        let corners = (0..6).map(|i| {
            // Não passa da borda inclinada.
            let p = center + Vec2::angled(TAU * i as f32 / 6.0) * (R - 1.0);
            let limit = rect.right() - (p.y - rect.top()).clamp(0.0, rect.height()) * SLANT - 1.5;
            pos2(p.x.min(limit), p.y)
        });
        let color = color.gamma_multiply(alpha * strength);
        painter.add(Shape::convex_polygon(corners.collect(), color, Stroke::NONE));
    }
}

/// Losango dourado que o jogo usa para dizer "tem algo aqui".
fn diamond(painter: &Painter, center: Pos2, half: f32) {
    let ring = |half: f32| {
        [vec2(0.0, -half), vec2(half, 0.0), vec2(0.0, half), vec2(-half, 0.0)]
            .iter()
            .map(|&d| center + d)
            .collect::<Vec<_>>()
    };
    painter.add(Shape::convex_polygon(ring(half), rgb(150, 122, 60), Stroke::NONE));
    painter.add(Shape::convex_polygon(ring(half * 0.62), rgb(255, 236, 160), Stroke::NONE));
    painter.add(Shape::closed_line(ring(half * 0.3), Stroke::new(1.2, rgb(190, 130, 30))));
}

/// Clarão oval que some nas bordas; soma luz ao que está atrás.
fn haze(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const SIDES: u32 = 32;
    let [r, g, b, _] = color.to_array();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::from_rgba_premultiplied(r, g, b, 0));
    for i in 0..SIDES {
        let edge = center + Vec2::angled(TAU * i as f32 / SIDES as f32) * radius;
        mesh.colored_vertex(edge, Color32::TRANSPARENT);
        mesh.add_triangle(0, i + 1, (i + 1) % SIDES + 1);
    }
    painter.add(mesh);
}

/// Luz que sai das bordas de uma placa e some a `spread` de distância; soma ao que
/// está atrás e não cobre a própria placa.
fn aura(painter: &Painter, rect: Rect, spread: f32, color: Color32) {
    /// Partes de cada canto arredondado.
    const TURNS: u32 = 8;
    let [r, g, b, _] = color.to_array();
    let light = Color32::from_rgba_premultiplied(r, g, b, 0);
    let corners = slab(rect);
    // Para fora do lado que sai do canto `i`; os cantos vêm no sentido horário.
    let normal = |i: usize| {
        let side = corners[(i + 1) % 4] - corners[i % 4];
        vec2(side.y, -side.x).normalized()
    };
    let mut mesh = Mesh::default();
    for (i, &corner) in corners.iter().enumerate() {
        let from = normal(i + 3).angle();
        let turn = (normal(i).angle() - from).rem_euclid(TAU);
        for step in 0..=TURNS {
            let out = Vec2::angled(from + turn * step as f32 / TURNS as f32);
            mesh.colored_vertex(corner, light);
            mesh.colored_vertex(corner + out * spread * 0.4, light.gamma_multiply(0.4));
            mesh.colored_vertex(corner + out * spread, Color32::TRANSPARENT);
        }
    }
    let spokes = mesh.vertices.len() as u32 / 3;
    for i in 0..spokes {
        let (a, b) = (i * 3, (i + 1) % spokes * 3);
        for ring in 0..2 {
            mesh.add_triangle(a + ring, a + ring + 1, b + ring);
            mesh.add_triangle(a + ring + 1, b + ring + 1, b + ring);
        }
    }
    painter.add(mesh);
}

/// Caixa preta dos campos, das caixas de marcar e das listas suspensas.
fn hollow(painter: &Painter, rect: Rect, focus: bool) {
    let edge = if focus { ICE } else { STEEL.gamma_multiply(0.8) };
    painter.rect(rect, 3, INK.gamma_multiply(0.85), Stroke::new(1.3, edge), StrokeKind::Inside);
}

fn name(response: &Response, role: Role, text: &str) {
    response.widget_info(|| WidgetInfo::labeled(role, true, text));
}

/// Quanto a peça está acesa com o mouse ou o teclado em cima.
fn focus_glow(ui: &Ui, response: &Response) -> f32 {
    let on = response.hovered() || response.has_focus();
    ui.ctx().animate_bool_with_time(response.id, on, secs(0.1))
}

/// Texto numa linha só, cortado com "…" se não couber.
pub fn text(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
    max: f32,
) -> Rect {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(max);
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(at, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Fundo da janela; `goal` de 0 a 1 passa do lado azul para o laranja.
/// No gol, um clarão leve sai de `from` a cada batida.
pub fn backdrop(painter: &Painter, rect: Rect, goal: f32, from: Pos2, kick: f32) {
    gradient(painter, rect, 0.0, FIELD, GOAL_FIELD, goal);
    if goal * kick > 0.0 {
        let light = rgb(70, 32, 8).gamma_multiply(goal * kick);
        haze(painter, from, Vec2::splat(rect.width() * 0.9), light);
    }
}

/// Barras das frequências atrás de tudo, do grave à esquerda ao agudo à direita, em pé
/// sobre `base` e com a inclinação das placas.
pub fn equalizer(painter: &Painter, all: Rect, base: f32, bars: &[f32], goal: f32) {
    const GAP: f32 = 7.0;
    let tallest = all.height() * 0.5;
    let pitch = all.width() / bars.len() as f32;
    let color = rgb(92, 178, 255).lerp_to_gamma(rgb(255, 206, 120), goal);
    let mut mesh = Mesh::default();
    for (i, &bar) in bars.iter().enumerate() {
        let height = bar * tallest;
        if height < 1.0 {
            continue;
        }
        let left = all.left() + pitch * i as f32 + GAP / 2.0;
        let right = left + pitch - GAP;
        // Mais forte na ponta, que é onde o olho acompanha o pulo; o texto fica legível.
        let rows = [(0.0, 0.05), (height, 0.10 + 0.16 * bar)];
        let first = mesh.vertices.len() as u32;
        for (up, alpha) in rows {
            let color = color.gamma_multiply(alpha);
            let shift = up * SLANT;
            // As laterais somem em um ponto, para a inclinação não serrilhar.
            for (x, color) in [
                (left - 0.6, Color32::TRANSPARENT),
                (left + 0.6, color),
                (right - 0.6, color),
                (right + 0.6, Color32::TRANSPARENT),
            ] {
                mesh.colored_vertex(pos2(x + shift, base - up), color);
            }
        }
        for v in first..first + 3 {
            mesh.add_triangle(v, v + 1, v + 4);
            mesh.add_triangle(v + 1, v + 4, v + 5);
        }
        let tip = pos2(left + height * SLANT, base - height);
        let line = Stroke::new(2.0, color.gamma_multiply(0.12 + 0.14 * bar));
        painter.line_segment([tip, tip + vec2(right - left, 0.0)], line);
    }
    painter.add(mesh);
}

/// Nome da página, enorme e quase da cor do fundo, como nas telas de seleção do jogo.
pub fn page_name(painter: &Painter, left: Pos2, all: Rect, text: &str, goal: f32, height: f32) {
    let t = (left.y - all.top()) / all.height();
    let color = sample(FIELD, t).lerp_to_gamma(sample(GOAL_FIELD, t), goal);
    let color = color.lerp_to_gamma(Color32::WHITE, 0.15);
    let style = Style::new(height, height * 0.15).italic();
    lettering::paint(painter, left, text, style, color);
}

/// Nome do app em duas linhas, inclinado, cada palavra com a cor de uma equipe.
/// No gol o fundo fica laranja, e o MUSIC clareia para continuar legível.
pub fn wordmark(painter: &Painter, left: Pos2, goal: f32) {
    const SIZE: f32 = 40.0;
    let words = [
        ("ROCKET", 0.0, Color32::WHITE, rgb(158, 222, 255)),
        (
            "MUSIC",
            33.0,
            rgb(255, 196, 84).lerp_to_gamma(rgb(255, 246, 214), goal),
            rgb(255, 116, 20).lerp_to_gamma(rgb(255, 206, 96), goal),
        ),
    ];
    let font = FontId::new(SIZE, FontFamily::Name(TITLE.into()));
    for (word, down, top, bottom) in words {
        let galley = painter.layout_no_wrap(word.into(), font.clone(), Color32::WHITE);
        let atlas = painter.fonts(|f| f.font_image_resolution());
        let unit = vec2(1.0 / atlas[0] as f32, 1.0 / atlas[1] as f32);
        for (offset, shadow) in [(vec2(0.0, 2.5), true), (Vec2::ZERO, false)] {
            for row in &galley.rows {
                let source = &row.visuals.mesh;
                let bounds = row.visuals.mesh_bounds;
                let mut mesh = Mesh::with_texture(TextureId::default());
                mesh.indices = source.indices.clone();
                mesh.vertices = source.vertices.iter().map(|v| {
                    let t = ((v.pos.y - bounds.top()) / bounds.height()).clamp(0.0, 1.0);
                    let at = v.pos - bounds.min.to_vec2();
                    // Inclina a partir da base da segunda linha, para as duas se alinharem.
                    let slant = (bounds.height() + 33.0 - down - at.y) * SLANT;
                    let color = if shadow {
                        INK.gamma_multiply(0.45)
                    } else {
                        top.lerp_to_gamma(bottom, t)
                    };
                    Vertex {
                        pos: left + at.to_vec2() + vec2(slant, down) + offset,
                        uv: (v.uv.to_vec2() * unit).to_pos2(),
                        color,
                    }
                }).collect();
                painter.add(mesh);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Tone {
    Blue,
    /// Só para o que tem a ver com gol.
    Goal,
}

pub fn button_width(label: &str) -> f32 {
    lettering::width(label, BUTTON) + 40.0
}

/// Botão com as letras desenhadas.
pub fn button(ui: &mut Ui, label: &str, min_width: f32, tone: Tone) -> Response {
    let size = vec2(button_width(label).max(min_width), BUTTON_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    name(&response, Role::Button, label);
    let lit = focus_glow(ui, &response);
    let down = response.is_pointer_button_down_on();
    let rect = rect.shrink(if down { 1.5 } else { 0.5 });
    let face = match tone {
        Tone::Blue => BLUE_FACE,
        Tone::Goal => EMBER_FACE,
    };
    plate(ui.painter(), rect, face, lit);
    let color = Color32::WHITE.lerp_to_gamma(DARK_TEXT, lit);
    lettering::paint_centered(ui.painter(), rect.center(), label, BUTTON, color);
    response
}

/// Uma linha do menu. O detalhe só aparece na escolhida.
pub struct Item {
    pub label: &'static str,
    pub detail: String,
    /// Há algo para ver ali.
    pub mark: bool,
}

/// Menu da esquerda, preso à borda da janela; devolve a página escolhida.
/// `opened` são os segundos desde que a janela abriu, para a entrada das placas.
pub fn menu(ui: &mut Ui, area: Rect, items: &[Item], mut selected: usize, opened: f32) -> usize {
    const SMALL: f32 = 42.0;
    const TALL: f32 = 62.0;
    let mut y = area.top();
    let before = selected;
    for (i, item) in items.iter().enumerate() {
        let id = ui.scope_id().with(("menu", i));
        let open = ui.ctx().animate_bool_with_time(id.with("aberta"), i == before, secs(0.16));
        let open = easing::cubic_out(open);
        let height = SMALL + (TALL - SMALL) * open;
        let spot = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), height));
        y += height + 5.0;
        let response = ui.interact(spot, id, Sense::click());
        if response.clicked() {
            selected = i;
        }
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == before, item.label));
        let hover = focus_glow(ui, &response) * (1.0 - open);

        // Cada placa entra um pouco depois da de cima.
        let time = ((opened - i as f32 * 0.05) / 0.28).clamp(0.0, 1.0);
        let time = if secs(1.0) == 0.0 { 1.0 } else { easing::cubic_out(time) };
        let slide = (1.0 - time) * -(area.width() + 20.0) + hover * 6.0;
        // Começa fora da janela: só a ponta direita mostra a inclinação.
        let rect = Rect::from_min_max(pos2(spot.left() - 30.0, spot.top()), spot.max);
        let rect = rect.translate(vec2(slide, 0.0));

        let painter = ui.painter();
        if open < 1.0 {
            ink_plate(painter, rect, 0.88 * (1.0 - open));
        }
        if hover > 0.0 {
            let face = |c: Color32| c.gamma_multiply(hover);
            let stops = [(0.0, face(BLUE_FACE[0].1)), (1.0, face(BLUE_FACE[2].1))];
            gradient(painter, rect, lean(rect), &stops, &stops, 0.0);
        }
        if open > 0.0 {
            let mut painter = painter.clone();
            painter.multiply_opacity(open);
            plate(&painter, rect, LIT, 1.0);
            hexes(&painter, rect, 1.0);
        }
        let color = Color32::WHITE.lerp_to_gamma(DARK_TEXT, open);
        let at = pos2(area.left() + MARGIN + slide, spot.center().y - 9.0 * open);
        lettering::paint(painter, at, item.label, MENU, color);
        if open > 0.05 {
            let at = pos2(at.x, spot.center().y + 12.0);
            lettering::paint(painter, at, &item.detail, DETAIL, color.gamma_multiply(open));
        }
        if item.mark {
            diamond(painter, pos2(rect.right() - 25.0, spot.center().y), 9.0);
        }
    }
    selected
}

/// Setinha em V; `half.y` negativo aponta para cima.
fn chevron(painter: &Painter, center: Pos2, half: Vec2, color: Color32) {
    let line = vec![
        center + vec2(-half.x, -half.y),
        center + vec2(0.0, half.y),
        center + vec2(half.x, -half.y),
    ];
    painter.add(Shape::line(line, Stroke::new(1.8, color)));
}

pub fn checkbox(ui: &mut Ui, on: bool, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
    let focus = response.hovered() || response.has_focus();
    hollow(ui.painter(), rect.shrink(1.0), focus);
    let grow = ui.ctx().animate_bool_with_time(response.id.with("marca"), on, secs(0.12));
    if grow > 0.0 {
        let mark = [(-6.5, -0.5), (-2.0, 4.5), (7.0, -5.5)]
            .iter()
            .map(|&(x, y)| rect.center() + vec2(x, y) * grow)
            .collect();
        ui.painter().add(Shape::line(mark, Stroke::new(3.5, ICE)));
    }
    response
}

/// Um estado que o usuário só observa: luz acesa ou apagada e o que ela quer dizer.
pub fn status(ui: &mut Ui, on: bool, text: &str) {
    let area = ui.available_rect_before_wrap();
    let at = pos2(area.left() + 7.0, area.center().y);
    let painter = ui.painter();
    if on {
        haze(painter, at, Vec2::splat(15.0), rgb(20, 90, 140));
        painter.circle_filled(at, 5.0, ICE);
    } else {
        painter.circle_stroke(at, 4.5, Stroke::new(1.5, STEEL));
    }
    let color = if on { Color32::WHITE } else { LABEL };
    let left = at + vec2(16.0, 0.0);
    self::text(painter, left, Align2::LEFT_CENTER, text, 16.0, color, area.right() - left.x);
}

/// Volume de 0 a 1, em tracinhos inclinados que acendem.
pub fn volume(ui: &mut Ui, value: &mut f32, width: f32) -> Response {
    const BARS: usize = 14;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click_and_drag());
    let before = *value;
    if let Some(at) = response.interact_pointer_pos() {
        *value = ((at.x - rect.left() - 4.0) / (rect.width() - 8.0)).clamp(0.0, 1.0);
    }
    if response.has_focus() {
        let steps = ui.input(|i| {
            i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32
        });
        *value = (*value + steps * 0.05).clamp(0.0, 1.0);
    }
    if *value != before {
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), "Volume"));

    let focus = focus_glow(ui, &response);
    let step = rect.width() / BARS as f32;
    let on = BLUE_TEXT.lerp_to_gamma(ICE, 0.4 + 0.6 * focus);
    for i in 0..BARS {
        let left = rect.left() + step * i as f32;
        let height = 8.0 + 12.0 * i as f32 / (BARS - 1) as f32;
        let bar = Rect::from_min_max(
            pos2(left, rect.bottom() - 3.0 - height),
            pos2(left + step - 0.5, rect.bottom() - 3.0),
        );
        let level = (*value * BARS as f32 - i as f32).clamp(0.0, 1.0);
        let off = STEEL.gamma_multiply(0.32 + 0.2 * focus);
        fill_slab(ui.painter(), bar, off.lerp_to_gamma(on, level));
    }
    response
}

/// Alto-falante ao lado do volume.
pub fn speaker(painter: &Painter, c: Pos2, color: Color32) {
    let at = |x: f32, y: f32| c + vec2(x, y);
    painter.rect_filled(Rect::from_min_max(at(-7.0, -3.0), at(-3.0, 3.0)), 0, color);
    let cone = vec![at(-4.0, -3.0), at(1.0, -7.0), at(1.0, 7.0), at(-4.0, 3.0)];
    painter.add(Shape::convex_polygon(cone, color, Stroke::NONE));
    let wave = (-3..=3).map(|i| at(2.0, 0.0) + Vec2::angled(i as f32 * 0.3) * 4.5).collect();
    painter.add(Shape::line(wave, Stroke::new(1.6, color)));
}

/// Lista suspensa; devolve a opção nova, se mudou.
pub fn dropdown(ui: &mut Ui, options: &[&str], selected: usize, label: &str) -> Option<usize> {
    let (rect, response) = ui.allocate_exact_size(vec2(220.0, 34.0), Sense::click());
    name(&response, Role::ComboBox, &format!("{label}: {}", options[selected]));
    let painter = ui.painter();
    let focus = response.hovered() || response.has_focus();
    hollow(painter, rect, focus);
    let color = if focus { ICE } else { BLUE_TEXT };
    chevron(painter, rect.right_center() - vec2(18.0, 0.0), vec2(5.5, 3.0), color);
    let at = rect.left_center() + vec2(12.0, 0.0);
    text(painter, at, Align2::LEFT_CENTER, options[selected], 16.0, Color32::WHITE, 170.0);

    let mut chosen = None;
    let frame = egui::Frame::NONE.fill(INK).stroke(Stroke::new(1.3, STEEL)).inner_margin(2);
    egui::Popup::menu(&response).gap(2.0).frame(frame).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, option) in options.iter().enumerate() {
            let size = vec2(rect.width() - 6.0, 32.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            name(&response, Role::MenuItem, option);
            let mut color = Color32::WHITE;
            if response.hovered() || response.has_focus() {
                gradient(ui.painter(), rect, 0.0, LIT, LIT, 0.0);
                color = DARK_TEXT;
            }
            let at = rect.left_center() + vec2(10.0, 0.0);
            text(ui.painter(), at, Align2::LEFT_CENTER, option, 16.0, color, 190.0);
            if response.clicked() {
                chosen = Some(i);
                ui.close();
            }
        }
    });
    chosen.filter(|&i| i != selected)
}

pub fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
    let id = ui.scope_id().with("campo");
    let focus = ui.memory(|m| m.has_focus(id));
    hollow(ui.painter(), rect, focus);
    let edit = egui::TextEdit::singleline(value)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(16.0))
        .text_color(Color32::WHITE)
        .margin(0)
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(egui::RichText::new(hint).size(16.0).color(LABEL.gamma_multiply(0.65)));
    // À parte, para a margem interna não encolher o espaço até a próxima peça.
    let inner = rect.shrink2(vec2(12.0, 6.0));
    ui.new_child(egui::UiBuilder::new().max_rect(inner)).put(inner, edit)
}

/// Barra de andamento; sem valor, uma luz corre de um lado para o outro.
pub fn progress(ui: &mut Ui, done: Option<f32>, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    fill_slab(ui.painter(), rect, INK.gamma_multiply(0.8));
    let (from, to) = match done {
        Some(done) => (0.0, done.clamp(0.0, 1.0)),
        None => {
            ui.ctx().request_repaint();
            let at = (ui.input(|i| i.time) * 1.8).sin() as f32 * 0.4 + 0.4;
            (at, at + 0.2)
        }
    };
    let track = rect.shrink2(vec2(3.0, 3.0));
    let x = |part: f32| track.left() + track.width() * part;
    let bar = Rect::from_x_y_ranges(x(from)..=x(to).max(x(from) + 6.0), track.y_range());
    fill_slab(ui.painter(), bar, ICE);
}

/// Nota do ícone do app, no lugar de uma capa que não existe.
fn note(painter: &Painter, c: Pos2, side: f32, color: Color32) {
    let at = |x: f32, y: f32| c + vec2(x, y) * side;
    let line = Stroke::new(side * 0.075, color);
    let stem = vec![at(-0.13, 0.2), at(-0.13, -0.17), at(0.2, -0.23), at(0.2, 0.14)];
    painter.add(Shape::line(stem, line));
    painter.circle_filled(at(-0.2, 0.2), side * 0.095, color);
    painter.circle_filled(at(0.13, 0.14), side * 0.095, color);
}

/// Capa quadrada ou, com `slanted`, cortada no formato das placas.
pub fn cover(painter: &Painter, mut rect: Rect, image: Option<&TextureHandle>, slanted: bool) {
    // A imagem aparece inteira: a inclinação cortaria os cantos e o texto das capas.
    if slanted && image.is_some() {
        rect = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    }
    let corners = if slanted && image.is_none() {
        slab(rect)
    } else {
        vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()]
    };
    let Some(image) = image else {
        painter.add(Shape::convex_polygon(corners, rgb(22, 58, 100), Stroke::NONE));
        let side = rect.width().min(rect.height());
        note(painter, rect.center(), side, BLUE_TEXT);
        return;
    };
    // A capa é quadrada: numa área larga, mostra só o meio dela.
    let scale = rect.width().max(rect.height());
    let mut mesh = Mesh::with_texture(image.id());
    for p in corners {
        let uv = (p - rect.center()) / scale + vec2(0.5, 0.5);
        mesh.vertices.push(Vertex { pos: p, uv: uv.to_pos2(), color: Color32::WHITE });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Capa que abre o seletor de imagem.
pub fn picture(ui: &mut Ui, image: Option<&TextureHandle>, side: f32, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    name(&response, Role::Button, label);
    cover(ui.painter(), rect, image, false);
    let edge = STEEL.lerp_to_gamma(ICE, focus_glow(ui, &response));
    ui.painter().rect_stroke(rect, 0, Stroke::new(1.5, edge), StrokeKind::Inside);
    response
}

/// Cartão de uma música de gol, no formato dos cartões de torneio do jogo.
/// Clicar tira a música do gol.
pub fn goal_card(ui: &mut Ui, title: &str, image: Option<&TextureHandle>, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    name(&response, Role::Button, &format!("Tirar do gol: {title}"));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let lit = focus_glow(ui, &response);
    let painter = ui.painter();
    let band = 38.0;
    let art = Rect::from_min_max(
        pos2(rect.left() + band * SLANT, rect.top()),
        pos2(rect.right(), rect.bottom() - band),
    );
    cover(painter, art, image, true);
    // Tarja do título, na mesma inclinação.
    let base = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - band),
        pos2(rect.right() - (rect.height() - band) * SLANT, rect.bottom()),
    );
    fill_slab(painter, base, INK.gamma_multiply(0.9));
    let edge = ORANGE.lerp_to_gamma(ICE, lit);
    painter.line_segment([base.left_top() + vec2(lean(base), 0.0), base.right_top()], Stroke::new(1.5, edge));
    painter.add(Shape::closed_line(slab(rect), Stroke::new(1.5, edge)));
    let at = base.left_center() + vec2(lean(base) + 6.0, 0.0);
    let label = if lit > 0.5 { "Tirar do gol" } else { title };
    let max = base.width() - 2.0 * lean(base) - 14.0;
    text(painter, at, Align2::LEFT_CENTER, label, 14.0, Color32::WHITE, max);
    response
}

/// Comandos de terminal numa caixa preta.
pub fn commands(ui: &mut Ui, lines: &[&str], width: f32) {
    let size = vec2(width, 24.0 * lines.len() as f32 + 16.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    hollow(ui.painter(), rect, false);
    for (i, line) in lines.iter().enumerate() {
        let at = rect.left_top() + vec2(14.0, 20.0 + 24.0 * i as f32);
        let font = FontId::monospace(15.0);
        ui.painter().text(at, Align2::LEFT_CENTER, line, font, Color32::WHITE);
    }
}

pub enum RowAction {
    Play,
    ToggleGoal,
    Remove,
}

pub struct Row<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub cover: Option<&'a TextureHandle>,
    pub current: bool,
    /// Se toca no gol. As músicas do jogo não têm: nem gol, nem lixeira.
    pub goal: Option<bool>,
}

pub struct Album<'a> {
    pub name: &'a str,
    pub cover: Option<&'a TextureHandle>,
    /// A música que toca é deste álbum.
    pub current: bool,
    pub open: bool,
    /// Sem som, a caixa não solta luz.
    pub playing: bool,
    pub pulse: Level,
}

pub enum AlbumAction {
    Toggle,
    /// Posição da música dentro do álbum.
    Song(usize, RowAction),
}

const ALBUM_HEIGHT: f32 = 60.0;
const ROW_HEIGHT: f32 = 50.0;
/// Linha de música na placa do álbum aberto, e o espaço entre elas.
const TRACK_HEIGHT: f32 = 34.0;
const TRACK_GAP: f32 = 2.0;
/// Margem de dentro da placa.
const PAD: f32 = 8.0;
/// Quanto cada música fechada aparece embaixo da anterior.
const PEEK: f32 = 7.0;
/// A força de cada uma que aparece; da quarta em diante, somem.
const FADE: [f32; 3] = [0.8, 0.5, 0.22];

/// Caixa do álbum com as músicas dele. Fechada, elas ficam empilhadas atrás;
/// aberta, mostra embaixo uma placa com a capa grande e a lista ao lado.
pub fn album_box(ui: &mut Ui, key: &str, album: &Album, songs: &[Row]) -> Option<AlbumAction> {
    let id = ui.scope_id().with(("album", key));
    let t = ui.ctx().animate_bool_with_time(id, album.open, secs(0.24));
    let t = easing::cubic_in_out(t);
    let width = ui.available_width();
    let side = (width * 0.26).clamp(90.0, 150.0);

    let stacked = PEEK * songs.len().min(FADE.len()) as f32;
    let listed = (TRACK_HEIGHT + TRACK_GAP) * songs.len() as f32 - TRACK_GAP;
    let panel_height = listed.max(side) + 2.0 * PAD;
    let height = ALBUM_HEIGHT + stacked + (panel_height - stacked) * t;
    let (all, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let head = Rect::from_min_size(all.min, vec2(width, ALBUM_HEIGHT));

    let painter = ui.painter().clone();
    if t > 0.0 {
        // A placa desce junto com as músicas, até onde acaba a borda de baixo da caixa.
        let panel = Rect::from_min_max(
            head.left_bottom(),
            pos2(head.right() - lean(head), all.bottom()),
        );
        let mut painter = painter.with_clip_rect(panel.intersect(painter.clip_rect()));
        painter.multiply_opacity(t);
        painter.rect_filled(panel, 0, INK.gamma_multiply(0.72));
        let art = Rect::from_min_size(panel.min + Vec2::splat(PAD), Vec2::splat(side));
        cover(&painter, art, album.cover, true);
    }

    let mut action = None;
    // Cada música só aparece abaixo da anterior: é o que as esconde umas atrás das outras.
    let mut above = head.bottom();
    for (i, song) in songs.iter().enumerate() {
        let shown = FADE.get(i).copied().unwrap_or(0.0);
        let opacity = shown + (1.0 - shown) * t;
        let step = (i + 1).min(FADE.len()) as f32;
        let closed = Rect::from_min_max(
            pos2(all.left() + 7.0 * step, head.bottom() - ROW_HEIGHT + PEEK * step),
            pos2(all.right() - 5.0 * step, head.bottom() + PEEK * step),
        );
        let top = head.bottom() + PAD + (TRACK_HEIGHT + TRACK_GAP) * i as f32;
        let open = Rect::from_min_max(
            pos2(all.left() + side + 2.0 * PAD, top),
            pos2(head.right() - lean(head) - PAD, top + TRACK_HEIGHT),
        );
        let rect = closed.lerp_towards(&open, t);
        let from = above;
        above = above.max(rect.bottom());
        if opacity <= 0.0 || rect.bottom() <= from {
            continue;
        }
        let clip = ui.clip_rect().intersect(Rect::everything_below(from));
        let builder = egui::UiBuilder::new().max_rect(rect).id_salt((key, i));
        let mut place = ui.new_child(builder);
        place.set_clip_rect(clip);
        place.multiply_opacity(opacity);
        // No meio do movimento as músicas não respondem.
        if let Some(clicked) = row_ui(&mut place, song, rect.height(), true)
            && t >= 1.0
        {
            action = Some(AlbumAction::Song(i, clicked));
        }
        if t < 1.0 {
            // O contorno separa as que estão empilhadas.
            let edge = Color32::WHITE.gamma_multiply(opacity * (1.0 - t));
            let painter = painter.with_clip_rect(clip);
            painter.add(Shape::closed_line(slab(rect), Stroke::new(1.3, edge)));
        }
    }

    // Fechado, a pilha inteira abre o álbum. Fica por cima das músicas escondidas.
    let hit = head.with_max_y(head.bottom() + stacked * (1.0 - t));
    let response = ui.interact(hit, id.with("caixa"), Sense::click());
    let state = if album.open { "aberto" } else { "fechado" };
    name(&response, Role::Button, &format!("Álbum {}, {state}", album.name));
    album_head(ui, head, album, songs.len(), focus_glow(ui, &response), t);
    if response.clicked() {
        action = Some(AlbumAction::Toggle);
    }
    action
}

fn album_head(ui: &Ui, rect: Rect, album: &Album, count: usize, hover: f32, open: f32) {
    let painter = ui.painter();
    if album.current {
        let Level { kick, energy } = album.pulse;
        let beat = (0.7 * kick + 0.3 * energy).clamp(0.0, 1.0);
        let id = ui.scope_id().with(("brilho", album.name));
        let on = ui.ctx().animate_bool_with_time(id, album.playing, secs(0.2));
        // A mesma luz em volta do medidor de boost, crescendo na batida.
        let spread = 16.0 + 14.0 * kick + 6.0 * energy;
        if on > 0.0 && ui.is_rect_visible(rect) {
            // Numa camada acima, para as faixas vizinhas não cobrirem a luz.
            let layer = LayerId::new(Order::Middle, id);
            let mut above = ui.ctx().layer_painter(layer);
            above.set_clip_rect(ui.clip_rect().expand(spread));
            above.multiply_opacity(ui.opacity());
            let color = rgb(200, 84, 10).gamma_multiply(on * (0.5 + 0.5 * kick));
            aura(&above, rect, spread, color);
        }
        gradient(painter, rect.shrink(0.5), lean(rect), EMBER_FACE, LIT_EMBER, beat);
        let center = pos2(rect.right() - rect.width() * 0.25, rect.center().y);
        let size = vec2(rect.width() * 0.22, rect.height() * 0.48);
        haze(painter, center, size, rgb(170, 70, 8).gamma_multiply(beat));
        let edge = ORANGE.lerp_to_gamma(GOLD, beat);
        painter.add(Shape::closed_line(slab(rect), Stroke::new(1.2 + 1.4 * beat, edge)));
    } else {
        // Opaca o bastante para as músicas passarem por trás.
        ink_plate(painter, rect, 0.72);
        if hover > 0.0 {
            let mut painter = painter.clone();
            painter.multiply_opacity(hover);
            plate(&painter, rect, BLUE_FACE, 0.0);
        }
    }
    let art = Rect::from_center_size(pos2(rect.left() + 41.0, rect.center().y), vec2(58.0, 50.0));
    cover(painter, art, album.cover, true);

    let left = art.right() + 12.0;
    let arrow = pos2(rect.right() - 36.0, rect.center().y);
    let max = arrow.x - 20.0 - left;
    let (name_color, count_color) = if album.current {
        (rgb(255, 236, 190), rgb(255, 205, 150))
    } else {
        (Color32::WHITE, LABEL)
    };
    let y = rect.center().y;
    let align = Align2::LEFT_CENTER;
    text(painter, pos2(left, y - 10.0), align, album.name, 17.0, name_color, max);
    let count = format!("Álbum, {count} músicas");
    text(painter, pos2(left, y + 12.0), align, &count, 12.5, count_color, max);
    // A seta aponta para o lado fechada e para baixo aberta.
    let turn = open * std::f32::consts::FRAC_PI_2;
    let points = [vec2(-3.0, -6.0), vec2(3.0, 0.0), vec2(-3.0, 6.0)];
    let turned = points.map(|p| arrow + egui::emath::Rot2::from_angle(turn) * p);
    painter.add(Shape::line(turned.to_vec(), Stroke::new(2.0, name_color)));
}

/// Faixa da lista: capa, nome e artista, lixeira e a bolinha de gol na ponta direita.
pub fn song_row(ui: &mut Ui, song: &Row) -> Option<RowAction> {
    row_ui(ui, song, ROW_HEIGHT, false)
}

/// A faixa; a de dentro do álbum é `compact`: sem capa, numa linha só.
fn row_ui(ui: &mut Ui, song: &Row, height: f32, compact: bool) -> Option<RowAction> {
    let size = vec2(ui.available_width(), height);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    row.widget_info(|| WidgetInfo::selected(Role::Button, true, song.current, song.title));
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let dot = Rect::from_center_size(rect.right_center() - vec2(28.0, 0.0), Vec2::splat(height.min(34.0)));
    let bin = Rect::from_center_size(dot.center() - vec2(44.0, 0.0), Vec2::splat(height.min(34.0)));
    let own = song.goal.map(|goal| {
        let on_dot = ui.interact(dot, row.id.with("gol"), Sense::click());
        let on_bin = ui.interact(bin, row.id.with("tirar"), Sense::click());
        on_dot.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, goal, "Tocar no gol"));
        name(&on_bin, Role::Button, "Tirar da lista");
        (goal, on_dot, on_bin)
    });

    let over = |r: &Response| r.hovered() || r.has_focus();
    let hover = over(&row) || own.as_ref().is_some_and(|(_, dot, bin)| over(dot) || over(bin));
    let hover = ui.ctx().animate_bool_with_time(row.id, hover, secs(0.1));
    let painter = ui.painter();
    if song.current {
        // A cor da "LOJA DE ITENS" do menu: brasa, com o nome em dourado.
        gradient(painter, rect.shrink(0.5), lean(rect), EMBER_FACE, EMBER_FACE, 0.0);
        painter.add(Shape::closed_line(slab(rect), Stroke::new(1.2, ORANGE)));
    } else {
        ink_plate(painter, rect, 0.42);
        if hover > 0.0 {
            let mut painter = painter.clone();
            painter.multiply_opacity(hover);
            plate(&painter, rect, BLUE_FACE, 0.0);
        }
    }
    let left = if compact {
        rect.left() + lean(rect) + 8.0
    } else {
        let art = Rect::from_center_size(pos2(rect.left() + 34.0, rect.center().y), vec2(48.0, 40.0));
        cover(painter, art, song.cover, true);
        art.right() + 12.0
    };
    let end = if own.is_some() { bin.left() - 8.0 } else { rect.right() - 24.0 };
    let max = end - left;
    let (name_color, artist_color) = if song.current {
        (rgb(255, 236, 190), rgb(255, 190, 120))
    } else {
        (Color32::WHITE, LABEL)
    };
    let y = rect.center().y;
    let title_y = if song.artist.is_empty() { y } else { y - 9.0 };
    let align = Align2::LEFT_CENTER;
    if compact {
        // O artista à direita; o título fica com o que sobrar.
        let artist = text(painter, pos2(end, y), Align2::RIGHT_CENTER, song.artist, 12.0, artist_color, max * 0.36);
        let max = artist.left() - 10.0 - left;
        text(painter, pos2(left, y), align, song.title, 14.0, name_color, max);
    } else {
        text(painter, pos2(left, title_y), align, song.title, 16.0, name_color, max);
        text(painter, pos2(left, y + 11.0), align, song.artist, 12.5, artist_color, max);
    }

    let Some((goal, on_dot, on_bin)) = own else {
        return row.clicked().then_some(RowAction::Play);
    };
    // A lixeira só aparece quando a faixa está em foco.
    let ink = if over(&on_bin) { rgb(255, 120, 110) } else { Color32::WHITE };
    trash(painter, bin.center(), ink.gamma_multiply(hover));
    goal_dot(ui, dot.center(), goal, over(&on_dot), row.id);

    if on_dot.on_hover_text("Tocar no gol").clicked() {
        Some(RowAction::ToggleGoal)
    } else if on_bin.on_hover_text("Tirar da lista").clicked() {
        Some(RowAction::Remove)
    } else {
        row.clicked().then_some(RowAction::Play)
    }
}

/// Bolinha que acende em laranja nas músicas de gol.
fn goal_dot(ui: &Ui, center: Pos2, on: bool, hover: bool, id: Id) {
    let on = ui.ctx().animate_bool_with_time(id.with("acesa"), on, secs(0.18));
    let painter = ui.painter();
    let edge = if hover { ORANGE } else { STEEL };
    painter.circle(center, 8.0, INK.gamma_multiply(0.8), Stroke::new(1.6, edge));
    if on > 0.0 {
        // Passa um pouco do tamanho antes de assentar.
        let size = on * (1.0 + 0.35 * (on * std::f32::consts::PI).sin());
        haze(painter, center, Vec2::splat(22.0 * size), rgb(200, 90, 10));
        painter.circle_filled(center, 9.0 * size, ORANGE);
        painter.circle_filled(center, 5.5 * size, rgb(255, 232, 150));
    }
}

fn trash(painter: &Painter, c: Pos2, color: Color32) {
    let line = Stroke::new(1.6, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    painter.line_segment([at(-7.0, -5.0), at(7.0, -5.0)], line);
    painter.add(Shape::line(
        vec![at(-2.5, -5.0), at(-2.5, -7.5), at(2.5, -7.5), at(2.5, -5.0)],
        line,
    ));
    painter.add(Shape::line(
        vec![at(-5.5, -5.0), at(-4.7, 7.5), at(4.7, 7.5), at(5.5, -5.0)],
        line,
    ));
    for x in [-1.8, 1.8] {
        painter.line_segment([at(x, -2.0), at(x, 4.8)], line);
    }
}

/// Barra de rolagem; devolve a nova posição quando é arrastada.
pub fn scroll_bar(ui: &mut Ui, rect: Rect, offset: f32, content: f32) -> Option<f32> {
    let hidden = content - rect.height();
    if hidden <= 0.5 {
        return None;
    }
    ui.painter().rect_filled(rect, 4, INK.gamma_multiply(0.5));
    let length = (rect.height() * rect.height() / content).max(48.0);
    let travel = rect.height() - length;
    let top = rect.top() + travel * (offset / hidden).clamp(0.0, 1.0);
    let handle = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), length));
    let grab = handle.expand2(vec2(5.0, 0.0));
    let response = ui.interact(grab, Id::unique("rolagem"), Sense::drag());
    let active = response.hovered() || response.dragged();
    let color = if active { ICE } else { EDGE };
    ui.painter().rect_filled(handle, 4, color);
    response
        .dragged()
        .then(|| (offset + response.drag_delta().y * hidden / travel.max(1.0)).clamp(0.0, hidden))
}

/// Anel entre dois ângulos, com as bordas suavizadas; `color` recebe de 0 a 1 ao longo dele.
fn ring(painter: &Painter, center: Pos2, radius: f32, width: f32, from: f32, to: f32, color: impl Fn(f32) -> Color32) {
    let steps = ((to - from).abs() * 14.0).ceil().max(1.0) as u32;
    let mut mesh = Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let direction = Vec2::angled(from + (to - from) * t);
        let color = color(t);
        let half = width / 2.0;
        for (r, c) in [
            (radius - half - 0.6, Color32::TRANSPARENT),
            (radius - half + 0.4, color),
            (radius + half - 0.4, color),
            (radius + half + 0.6, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(center + direction * r, c);
        }
        if i > 0 {
            for lane in 0..3 {
                let v = (i - 1) * 4 + lane;
                mesh.add_triangle(v, v + 1, v + 4);
                mesh.add_triangle(v + 1, v + 4, v + 5);
            }
        }
    }
    painter.add(mesh);
}

/// Como o medidor de boost está.
pub struct Boost {
    /// Quanto falta da música, de 1 a 0, se der para saber.
    pub fuel: Option<f32>,
    pub playing: bool,
    /// Desenha as fagulhas; falso com a janela atrás do jogo, para não gastar vídeo.
    pub sparks: bool,
    /// A batida e a força da música agora.
    pub level: Level,
    /// Relógio das fagulhas, que corre mais nas batidas.
    pub burn: f32,
    /// Quanto falta, como "1:23".
    pub left: String,
}

pub const BOOST_RADIUS: f32 = 52.0;

/// O medidor de boost do canto da partida: gasta conforme a música toca e, ao clicar,
/// toca ou pausa.
pub fn boost(ui: &mut Ui, center: Pos2, state: &Boost) -> Response {
    const START: f32 = TAU * 0.375;
    const SWEEP: f32 = TAU * 0.75;
    let rect = Rect::from_center_size(center, Vec2::splat(BOOST_RADIUS * 2.0));
    let response = ui.interact(rect, ui.scope_id().with("boost"), Sense::click());
    name(&response, Role::Button, if state.playing { "Pausar" } else { "Tocar" });
    let lit = focus_glow(ui, &response);
    let on = ui.ctx().animate_bool_with_time(response.id.with("tocando"), state.playing, secs(0.2));
    let painter = ui.painter();
    let radius = BOOST_RADIUS - 8.0;
    let Level { kick, energy } = state.level;
    let width = 11.0 + 4.0 * kick;

    if on > 0.0 {
        haze(painter, center, Vec2::splat(BOOST_RADIUS * (1.6 + 0.6 * kick)), rgb(170, 70, 8).gamma_multiply(on * (0.5 + 0.5 * kick)));
    }
    painter.circle_filled(center, BOOST_RADIUS, INK);
    ring(painter, center, radius, 11.0, START, START + SWEEP, |_| rgb(48, 34, 34));
    let fuel = state.fuel.unwrap_or(0.0).clamp(0.0, 1.0);
    let tip = START + SWEEP * fuel;
    if fuel > 0.0 {
        let cold = rgb(150, 92, 52);
        ring(painter, center, radius, width, START, tip, |t| {
            let hot = rgb(226, 74, 10).lerp_to_gamma(rgb(255, 206, 84), (t * t + 0.35 * kick).min(1.0));
            cold.lerp_to_gamma(hot, 0.35 + 0.65 * on)
        });
    }
    if state.playing && state.fuel.is_some() {
        let head = center + Vec2::angled(tip) * radius;
        haze(painter, head, Vec2::splat(15.0 + 16.0 * kick), rgb(255, 150, 40));
        painter.circle_filled(head, 3.2 + 2.6 * kick, rgb(255, 250, 225));
        // Fagulhas que voam para o lado já gasto e abrem para fora.
        let count = if state.sparks { 8.0 + 14.0 * energy + 10.0 * kick } else { 0.0 };
        for i in 0..count.ceil() as u32 {
            let seed = i as f32 * 0.618_034;
            let life = (state.burn * (0.9 + 0.5 * seed.fract()) + seed * 7.3).fract();
            let angle = tip + life * (0.35 + 0.3 * (seed * 3.7).fract());
            let out = radius + ((seed * 5.1).fract() - 0.3) * (34.0 + 34.0 * kick) * life;
            let at = center + Vec2::angled(angle) * out;
            // A última entra e sai aos poucos, para o número delas não piscar.
            let heat = (1.0 - life) * (count - i as f32).min(1.0);
            let color = rgb(230, 60, 5).lerp_to_gamma(rgb(255, 226, 130), heat * heat);
            haze(painter, at, Vec2::splat(2.0 + (6.0 + 4.0 * kick) * heat), color.gamma_multiply(heat));
        }
    }

    let color = Color32::WHITE.lerp_to_gamma(GOLD, lit);
    if lit > 0.0 {
        painter.circle_stroke(center, radius - 9.0, Stroke::new(1.5, GOLD.gamma_multiply(lit)));
    }
    let size = if response.is_pointer_button_down_on() { 0.9 } else { 1.0 };
    let middle = center - vec2(0.0, 2.0);
    if state.playing {
        for x in [-6.5, 6.5] {
            let bar = Rect::from_center_size(middle + vec2(x, 0.0) * size, vec2(9.0, 25.0) * size);
            fill_slab(painter, bar, color);
        }
    } else {
        let arrow = [(-8.0, -13.0), (14.0, 0.0), (-8.0, 13.0)];
        let arrow = arrow.iter().map(|&(x, y)| middle + vec2(x, y) * size).collect();
        painter.add(Shape::convex_polygon(arrow, color, Stroke::NONE));
    }
    let at = center + vec2(0.0, radius - 6.0);
    lettering::paint_centered(painter, at, &state.left, Style::new(9.5, 1.4), GOLD);
    response
}

/// A explosão do gol: ondas e riscos que saem do medidor. `age` em segundos.
pub fn burst(painter: &Painter, center: Pos2, reach: f32, age: f32) {
    const LENGTH: f32 = 0.9;
    let t = age / LENGTH;
    if !(0.0..1.0).contains(&t) || secs(1.0) == 0.0 {
        return;
    }
    let (out, fade) = (easing::cubic_out(t), (1.0 - t) * (1.0 - t));
    haze(painter, center, Vec2::splat(reach * (0.3 + 0.7 * out)), rgb(255, 170, 70).gamma_multiply(fade));
    for (delay, width) in [(1.0, 26.0), (0.72, 10.0)] {
        let color = rgb(255, 232, 170).gamma_multiply(fade * 0.7);
        let stroke = Stroke::new(width * (1.0 - t), color);
        painter.circle_stroke(center, reach * out * delay, stroke);
    }
    for i in 0..26 {
        let seed = i as f32 * 0.618_034;
        let direction = Vec2::angled(seed * TAU);
        let far = reach * out * (0.5 + 0.6 * (seed * 4.3).fract());
        let near = far * (0.72 + 0.2 * t);
        let color = rgb(255, 214, 120).gamma_multiply(fade);
        painter.line_segment([center + direction * near, center + direction * far], Stroke::new(3.0, color));
    }
}

/// Aviso de que os arquivos arrastados podem ser soltos.
pub fn drop_here(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0, INK.gamma_multiply(0.8));
    let frame = rect.shrink(26.0);
    painter.rect_stroke(frame, 0, Stroke::new(3.0, ICE), StrokeKind::Inside);
    let style = Style::new(28.0, 3.4).italic();
    lettering::paint_centered(painter, rect.center(), "SOLTE PARA ADICIONAR", style, ICE);
}

/// Título de um grupo de opções.
pub fn heading(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    lettering::paint(ui.painter(), rect.left_center(), text, MENU, BLUE_TEXT);
}

/// Texto curto com as letras desenhadas, encostado à direita.
pub fn number(painter: &Painter, right: Pos2, text: &str) {
    let style = Style::new(12.0, 1.6);
    lettering::paint(painter, right - vec2(lettering::width(text, style), 0.0), text, style, ICE);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uma janela de mentira de 800x600, com eventos de mouse.
    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, mut draw: impl FnMut(&mut Ui)) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| draw(ui)).textures_delta.clear();
    }

    fn click(ctx: &egui::Context, at: Pos2, mut draw: impl FnMut(&mut Ui)) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(ctx, vec![], &mut draw);
        frame(ctx, vec![egui::Event::PointerMoved(at)], &mut draw);
        frame(ctx, vec![press(true)], &mut draw);
        frame(ctx, vec![press(false)], &mut draw);
        frame(ctx, vec![], &mut draw);
    }

    fn row(title: &str) -> Row<'_> {
        Row { title, artist: "", cover: None, current: false, goal: Some(false) }
    }

    #[test]
    fn volume_follows_the_mouse() {
        let (ctx, mut value) = (egui::Context::default(), 0.0);
        click(&ctx, pos2(120.0, 13.0), |ui| {
            volume(ui, &mut value, 240.0);
        });
        assert!((value - 0.5).abs() < 0.02, "{value}");
    }

    #[test]
    fn dropdown_opens_and_picks_an_option() {
        let (ctx, mut chosen) = (egui::Context::default(), None);
        let mut draw = |ui: &mut Ui| {
            if let Some(i) = dropdown(ui, &["Aleatória", "Sequencial"], 0, "Ordem") {
                chosen = Some(i);
            }
        };
        click(&ctx, pos2(50.0, 14.0), &mut draw);
        click(&ctx, pos2(50.0, 75.0), &mut draw);
        assert_eq!(chosen, Some(1));
    }

    #[test]
    fn each_part_of_a_song_row_has_its_own_action() {
        for (x, expected) in [(100.0, "tocar"), (728.0, "tirar"), (772.0, "gol")] {
            let (ctx, mut got) = (egui::Context::default(), "");
            click(&ctx, pos2(x, 18.0), |ui| match song_row(ui, &row("a")) {
                Some(RowAction::Play) => got = "tocar",
                Some(RowAction::Remove) => got = "tirar",
                Some(RowAction::ToggleGoal) => got = "gol",
                None => {}
            });
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn a_closed_album_opens_by_the_stack_and_an_open_one_plays_its_songs() {
        let songs = [row("a"), row("b")];
        for (open, y, expected) in [(false, 30.0, "abrir"), (false, 70.0, "abrir"), (true, 30.0, "abrir"), (true, 85.0, "tocar 0"), (true, 121.0, "tocar 1")] {
            let (ctx, mut got) = (egui::Context::default(), String::new());
            let album = Album { name: "x", cover: None, current: true, open, playing: true, pulse: Level::default() };
            click(&ctx, pos2(400.0, y), |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                match album_box(ui, "x", &album, &songs) {
                    Some(AlbumAction::Toggle) => got = "abrir".into(),
                    Some(AlbumAction::Song(i, RowAction::Play)) => got = format!("tocar {i}"),
                    _ => {}
                }
            });
            assert_eq!(got, expected, "aberto: {open}, y: {y}");
        }
    }

    #[test]
    fn clicking_a_menu_item_selects_it() {
        let (ctx, mut page) = (egui::Context::default(), 0);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 300.0));
        let item = |label| Item { label, detail: String::new(), mark: false };
        let items = [item("AAA"), item("BBB")];
        click(&ctx, pos2(80.0, 85.0), |ui| page = menu(ui, area, &items, page, 9.0));
        assert_eq!(page, 1);
    }

    #[test]
    fn clicking_the_boost_meter_toggles_the_music() {
        let (ctx, mut clicks) = (egui::Context::default(), 0);
        let state = Boost { fuel: Some(0.5), playing: true, sparks: true, level: Level { kick: 1.0, energy: 1.0 }, burn: 0.0, left: "1:00".into() };
        click(&ctx, pos2(210.0, 205.0), |ui| {
            clicks += usize::from(boost(ui, pos2(200.0, 200.0), &state).clicked());
        });
        assert_eq!(clicks, 1);
    }
}
