//! Peças da janela com a aparência dos menus do Rocket League.
//! Medidas e cores tiradas de capturas do jogo em 1920x1080.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, Galley, pos2, epaint::TextShape, text::LayoutJob, text::TextWrapping, vec2,
};

use crate::lettering::{self, Style};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const LABEL: Color32 = rgb(190, 197, 208);
pub const BLUE_TEXT: Color32 = rgb(66, 165, 245);
pub const GOLD: Color32 = rgb(255, 217, 120);
const NEON: Color32 = rgb(176, 245, 255);
const GLOW: Color32 = rgb(40, 150, 255);
/// Texto sobre as peças acesas.
const DARK_TEXT: Color32 = rgb(18, 104, 146);
const EDGE: Color32 = rgb(74, 146, 187);
const STEEL: Color32 = rgb(82, 138, 170);

/// Famílias registradas em `ui::fonts`.
pub const BOLD: &str = "negrito";
pub const TITLE: &str = "jost";
const BUTTON_TEXT: f32 = 15.5;
/// Letras desenhadas dos botões e das abas.
const DRAWN_TEXT: Style = Style::new(13.5, 1.8);
pub const BUTTON_HEIGHT: f32 = 35.0;

type Stops<'a> = &'a [(f32, Color32)];
const FACE: Stops = &[
    (0.0, rgb(27, 73, 107)),
    (0.45, rgb(29, 74, 107)),
    (1.0, rgb(36, 97, 145)),
];
const LIT: Stops = &[
    (0.0, rgb(188, 238, 255)),
    (0.45, rgb(203, 243, 255)),
    (1.0, rgb(254, 255, 255)),
];
const HOLLOW: Stops = &[(0.0, rgb(2, 6, 10)), (0.4, rgb(7, 9, 12)), (1.0, rgb(38, 39, 41))];

/// Degradê vertical num retângulo inclinado `lean` pontos para a direita no topo.
fn gradient(painter: &Painter, rect: Rect, lean: f32, stops: Stops, blend: Option<(Stops, f32)>) {
    let color = |stops: Stops, t: f32| {
        let next = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
        let (b, a) = (stops[next], stops[next.saturating_sub(1)]);
        let span = (b.0 - a.0).max(f32::EPSILON);
        a.1.lerp_to_gamma(b.1, ((t - a.0) / span).clamp(0.0, 1.0))
    };
    let mut mesh = Mesh::default();
    for (i, &(t, _)) in stops.iter().enumerate() {
        let mut c = color(stops, t);
        if let Some((other, amount)) = blend {
            c = c.lerp_to_gamma(color(other, t), amount);
        }
        let y = rect.top() + rect.height() * t;
        let shift = lean * (1.0 - t);
        mesh.colored_vertex(pos2(rect.left() + shift, y), c);
        mesh.colored_vertex(pos2(rect.right() - lean + shift, y), c);
        if i > 0 {
            let v = i as u32 * 2;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v, v + 1);
        }
    }
    painter.add(mesh);
}

/// Clarão oval que some nas bordas.
fn haze(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const SIDES: u32 = 40;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..SIDES {
        let angle = std::f32::consts::TAU * i as f32 / SIDES as f32;
        let edge = center + Vec2::angled(angle) * radius;
        mesh.colored_vertex(edge, Color32::TRANSPARENT);
        mesh.add_triangle(0, i + 1, (i + 1) % SIDES + 1);
    }
    painter.add(mesh);
}

fn outline(rect: Rect, lean: f32) -> Vec<Pos2> {
    let corners = [
        pos2(rect.left() + lean, rect.top()),
        rect.right_top(),
        pos2(rect.right() - lean, rect.bottom()),
        rect.left_bottom(),
    ];
    // Corta um pouco cada canto, para ficarem arredondados.
    (0..4)
        .flat_map(|i| {
            let at = corners[i];
            let before = (corners[(i + 3) % 4] - at).normalized() * 2.0;
            let after = (corners[(i + 1) % 4] - at).normalized() * 2.0;
            [at + before, at + (before + after) * 0.25, at + after]
        })
        .collect()
}

/// Peça padrão: face azul, borda e brilho; `lit` de 0 a 1 acende em branco.
fn plate(painter: &Painter, rect: Rect, lean: f32, lit: f32) {
    let edge = outline(rect, lean);
    for (width, strength) in [(9.0, 0.05), (5.0, 0.12)] {
        let glow = GLOW.gamma_multiply(strength * (1.0 + 2.5 * lit));
        painter.add(Shape::closed_line(edge.clone(), Stroke::new(width, glow)));
    }
    gradient(painter, rect.shrink(0.5), lean, FACE, Some((LIT, lit)));
    let color = EDGE.gamma_multiply(0.85).lerp_to_gamma(rgb(225, 250, 255), lit);
    painter.add(Shape::closed_line(edge, Stroke::new(1.5, color)));
}

/// Caixa preta dos campos, das caixas de marcar e das listas suspensas.
fn hollow(painter: &Painter, rect: Rect, focus: bool) {
    painter.rect_stroke(rect, 4, Stroke::new(5.0, Color32::from_black_alpha(45)), StrokeKind::Middle);
    gradient(painter, rect.shrink(1.0), 0.0, HOLLOW, None);
    let edge = if focus { NEON } else { STEEL };
    painter.rect_stroke(rect, 3, Stroke::new(1.5, edge), StrokeKind::Middle);
}

fn name(response: &Response, role: Role, text: &str) {
    response.widget_info(|| WidgetInfo::labeled(role, true, text));
}

/// Quanto a peça está acesa com o mouse ou o teclado em cima.
fn focus_glow(ui: &Ui, response: &Response) -> f32 {
    let on = response.hovered() || response.has_focus();
    ui.ctx().animate_bool_with_time(response.id, on, 0.1)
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

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Rótulo em negrito, numa linha só.
pub fn caps(painter: &Painter, at: Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    painter.text(at, align, text, bold(size), color);
}

/// Texto com brilho de neon em volta: cópias espalhadas e fracas atrás dele.
fn neon(painter: &Painter, rect: Rect, galley: Arc<Galley>) {
    for (radius, strength) in [(5.0, 0.025), (3.0, 0.045), (1.5, 0.08)] {
        for i in 0..16 {
            let angle = std::f32::consts::TAU * i as f32 / 16.0;
            let at = rect.min + Vec2::angled(angle) * radius;
            let color = GLOW.gamma_multiply(strength);
            painter.add(TextShape::new(at, galley.clone(), color).with_override_text_color(color));
        }
    }
    painter.galley(rect.min, galley, NEON);
}

/// Fundo da janela inteira, com o título em neon.
pub fn backdrop(painter: &Painter, rect: Rect, title: &str) {
    let stops: Stops = &[
        (0.0, rgb(42, 70, 122)),
        (0.18, rgb(41, 68, 119)),
        (0.6, rgb(20, 32, 64)),
        (0.86, rgb(9, 8, 24)),
        (1.0, rgb(9, 6, 18)),
    ];
    gradient(painter, rect, 0.0, stops, None);
    painter.rect_stroke(rect, 0, Stroke::new(2.0, rgb(58, 98, 136)), StrokeKind::Inside);
    let center = pos2(rect.center().x, rect.top() + 39.0);
    let font = FontId::new(42.0, FontFamily::Name(TITLE.into()));
    let galley = painter.layout_no_wrap(title.into(), font, NEON);
    let area = Align2::CENTER_CENTER.anchor_size(center, galley.size());
    haze(painter, center, vec2(area.width() * 0.75, 46.0), GLOW.gamma_multiply(0.5));
    neon(painter, area, galley);
}

/// Painel onde fica o conteúdo da aba.
pub fn panel(painter: &Painter, rect: Rect) {
    let stops: Stops = &[
        (0.0, rgb(31, 52, 90)),
        (0.5, rgb(22, 35, 65)),
        (0.8, rgb(13, 15, 32)),
        (1.0, rgb(12, 8, 20)),
    ];
    gradient(painter, rect, 0.0, stops, None);
    painter.rect_stroke(rect, 4, Stroke::new(1.5, rgb(39, 79, 130)), StrokeKind::Middle);
}

/// Botão com as letras desenhadas.
pub fn button(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    let width = lettering::width(label, DRAWN_TEXT) + 36.0;
    plated(ui, label, width.max(min_width), |painter, center, color| {
        lettering::paint_centered(painter, center, label, DRAWN_TEXT, color);
    })
}

/// O mesmo botão, escrito com a fonte dos textos.
pub fn text_button(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    let font = bold(BUTTON_TEXT);
    let galley = ui.painter().layout_no_wrap(label.into(), font, Color32::WHITE);
    let width = galley.size().x + 36.0;
    plated(ui, label, width.max(min_width), |painter, center, color| {
        caps(painter, center, Align2::CENTER_CENTER, label, BUTTON_TEXT, color);
    })
}

fn plated(
    ui: &mut Ui,
    label: &str,
    width: f32,
    write: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let size = vec2(width, BUTTON_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    name(&response, Role::Button, label);
    let lit = focus_glow(ui, &response);
    let rect = rect.shrink(if response.is_pointer_button_down_on() { 1.0 } else { 0.0 });
    plate(ui.painter(), rect, 6.0, lit);
    let color = Color32::WHITE.lerp_to_gamma(DARK_TEXT, lit);
    write(ui.painter(), rect.center(), color);
    response
}

/// Abas centralizadas em `rect`; devolve a escolhida.
pub fn tabs(ui: &mut Ui, rect: Rect, labels: &[&str], mut selected: usize) -> usize {
    const GAP: f32 = 4.0;
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| lettering::width(l, DRAWN_TEXT) + 30.0)
        .collect();
    let total = widths.iter().sum::<f32>() + GAP * (labels.len() - 1) as f32;
    let mut x = rect.center().x - total / 2.0;
    let mut spots = Vec::new();
    for (i, (label, width)) in labels.iter().zip(widths).enumerate() {
        let spot = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        x += width + GAP;
        let response = ui.interact(spot, ui.scope_id().with(("aba", i)), Sense::click());
        if response.clicked() {
            selected = i;
        }
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == selected, label));
        let hover = focus_glow(ui, &response) * 0.35;
        spots.push((spot, hover));
    }
    // A escolhida por último: o brilho dela passa por cima das vizinhas.
    for (i, (spot, hover)) in spots.iter().enumerate().filter(|(i, _)| *i != selected) {
        plate(ui.painter(), *spot, 6.0, *hover);
        let center = spot.center();
        lettering::paint_centered(ui.painter(), center, labels[i], DRAWN_TEXT, Color32::WHITE);
    }
    let spot = spots[selected].0;
    let painter = ui.painter();
    let (x, y) = (spot.center().x, spot.bottom());
    haze(painter, pos2(x, y + 8.0), vec2(38.0, 26.0), GLOW.gamma_multiply(0.7));
    plate(painter, spot, 6.0, 1.0);
    // Ponta para baixo, com a setinha.
    let tip = [(-20.0, -1.0), (20.0, -1.0), (5.0, 15.0), (2.0, 16.5), (-2.0, 16.5), (-5.0, 15.0)];
    let tip = tip.iter().map(|(dx, dy)| pos2(x + dx, y + dy)).collect();
    painter.add(Shape::convex_polygon(tip, Color32::WHITE, Stroke::NONE));
    chevron(painter, pos2(x, y + 4.0), vec2(7.0, 4.5), DARK_TEXT);
    lettering::paint_centered(painter, spot.center(), labels[selected], DRAWN_TEXT, DARK_TEXT);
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

fn check_mark(painter: &Painter, center: Pos2) {
    let mark: Vec<Pos2> = [(-6.5, -0.5), (-2.0, 4.5), (7.0, -5.5)]
        .iter()
        .map(|&(x, y)| center + vec2(x, y))
        .collect();
    painter.add(Shape::line(mark.clone(), Stroke::new(8.0, GLOW.gamma_multiply(0.3))));
    painter.add(Shape::line(mark, Stroke::new(3.5, rgb(225, 250, 255))));
}

pub fn checkbox(ui: &mut Ui, on: bool, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
    hollow(ui.painter(), rect.shrink(1.0), response.hovered() || response.has_focus());
    if on {
        check_mark(ui.painter(), rect.center());
    }
    response
}

/// A mesma caixa, só para mostrar um estado.
pub fn indicator(ui: &mut Ui, on: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    hollow(ui.painter(), rect.shrink(1.0), false);
    if on {
        check_mark(ui.painter(), rect.center());
    }
}

/// Barra de 0 a 1, com a porcentagem ao lado.
pub fn slider(ui: &mut Ui, value: &mut f32, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(240.0, 26.0), Sense::click_and_drag());
    let travel = rect.x_range().shrink(6.0);
    let before = *value;
    if let Some(at) = response.interact_pointer_pos() {
        *value = ((at.x - travel.min) / travel.span()).clamp(0.0, 1.0);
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
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), label));

    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 9.0));
    painter.rect_filled(track.expand(3.0), 7, Color32::from_black_alpha(40));
    painter.rect_filled(track, 4, rgb(6, 9, 14));
    painter.rect_stroke(track, 4, Stroke::new(1.5, STEEL), StrokeKind::Middle);
    let x = travel.min + travel.span() * *value;
    let mut fill = Mesh::default();
    let (top, bottom) = (rect.center().y - 1.8, rect.center().y + 1.8);
    for (x, c) in [(track.left() + 3.0, rgb(120, 195, 255)), (x, Color32::WHITE)] {
        fill.colored_vertex(pos2(x, top), c);
        fill.colored_vertex(pos2(x, bottom), c);
    }
    fill.add_triangle(0, 1, 2);
    fill.add_triangle(1, 2, 3);
    painter.add(fill);
    let handle = Rect::from_center_size(pos2(x, rect.center().y), vec2(9.0, 18.0));
    painter.rect_filled(handle.expand(1.5), 3, Color32::from_black_alpha(90));
    let lit = focus_glow(ui, &response);
    let color = STEEL.lerp_to_gamma(rgb(203, 243, 255), lit);
    painter.rect_filled(handle, 2, color);

    let percent = format!("{:.0}%", *value * 100.0);
    let at = pos2(rect.right() + 10.0, rect.center().y);
    text(painter, at, Align2::LEFT_CENTER, &percent, 17.0, Color32::WHITE, 60.0);
    response
}

/// Lista suspensa; devolve a opção nova, se mudou.
pub fn dropdown(ui: &mut Ui, options: &[&str], selected: usize, label: &str) -> Option<usize> {
    let (rect, response) = ui.allocate_exact_size(vec2(240.0, 29.0), Sense::click());
    name(&response, Role::ComboBox, &format!("{label}: {}", options[selected]));
    let painter = ui.painter();
    let body = rect.shrink(1.0);
    hollow(painter, body, response.hovered() || response.has_focus());
    let arrow = Rect::from_min_max(pos2(body.right() - 27.0, body.top()), body.max);
    let steel: Stops = &[(0.0, rgb(92, 151, 184)), (1.0, rgb(62, 108, 141))];
    gradient(painter, arrow.shrink(0.5), 0.0, steel, None);
    let c = arrow.center();
    let triangle = vec![c + vec2(-7.0, -4.0), c + vec2(7.0, -4.0), c + vec2(0.0, 5.0)];
    painter.add(Shape::convex_polygon(triangle, Color32::BLACK, Stroke::NONE));
    let at = pos2(body.left() + 6.0, body.center().y);
    text(painter, at, Align2::LEFT_CENTER, options[selected], 17.0, Color32::WHITE, 200.0);

    let mut chosen = None;
    let frame = egui::Frame::NONE
        .fill(rgb(7, 9, 12))
        .stroke(Stroke::new(1.5, STEEL))
        .inner_margin(2);
    egui::Popup::menu(&response).gap(1.0).frame(frame).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, option) in options.iter().enumerate() {
            let size = vec2(body.width() - 4.0, 28.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            name(&response, Role::MenuItem, option);
            let mut color = Color32::WHITE;
            if response.hovered() || response.has_focus() {
                gradient(ui.painter(), rect, 0.0, LIT, None);
                color = DARK_TEXT;
            }
            let at = pos2(rect.left() + 4.0, rect.center().y);
            text(ui.painter(), at, Align2::LEFT_CENTER, option, 17.0, color, 200.0);
            if response.clicked() {
                chosen = Some(i);
                ui.close();
            }
        }
    });
    chosen.filter(|&i| i != selected)
}

pub fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 29.0), Sense::hover());
    let id = ui.scope_id().with("campo");
    let focus = ui.memory(|m| m.has_focus(id));
    hollow(ui.painter(), rect.shrink(1.0), focus);
    let edit = egui::TextEdit::singleline(value)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(17.0))
        .text_color(Color32::WHITE)
        .margin(0)
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(egui::RichText::new(hint).size(17.0).color(LABEL.gamma_multiply(0.6)));
    ui.put(rect.shrink2(vec2(8.0, 4.0)), edit)
}

pub enum RowAction {
    Play,
    ToggleGoal,
    Remove,
}

/// Faixa da lista: nome, lixeira e a bolinha de gol na ponta direita.
pub fn song_row(ui: &mut Ui, title: &str, current: bool, goal: bool) -> Option<RowAction> {
    let size = vec2(ui.available_width(), 36.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    row.widget_info(|| WidgetInfo::selected(Role::Button, true, current, title));
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let dot = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), Vec2::splat(30.0));
    let bin = Rect::from_center_size(dot.center() - vec2(44.0, 0.0), Vec2::splat(30.0));
    let on_dot = ui.interact(dot, row.id.with("gol"), Sense::click());
    let on_bin = ui.interact(bin, row.id.with("tirar"), Sense::click());
    on_dot.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, goal, "Tocar no gol"));
    name(&on_bin, Role::Button, "Tirar da lista");

    let hover = row.hovered() || row.has_focus() || on_dot.hovered() || on_bin.hovered();
    let hover = ui.ctx().animate_bool_with_time(row.id, hover, 0.1);
    let painter = ui.painter();
    let lit = if current { 1.0 } else { hover * 0.22 };
    plate(painter, rect.shrink2(vec2(3.0, 1.0)), 0.0, lit);
    let color = if current { DARK_TEXT } else { Color32::WHITE };
    let at = pos2(rect.left() + 18.0, rect.center().y);
    let max = bin.left() - at.x - 10.0;
    text(painter, at, Align2::LEFT_CENTER, title, 17.0, color, max);
    trash(painter, bin.center(), if on_bin.hovered() { rgb(230, 70, 70) } else { color });
    goal_dot(painter, dot.center(), goal, on_dot.hovered(), current);

    if on_dot.on_hover_text("Tocar no gol").clicked() {
        Some(RowAction::ToggleGoal)
    } else if on_bin.on_hover_text("Tirar da lista").clicked() {
        Some(RowAction::Remove)
    } else {
        row.clicked().then_some(RowAction::Play)
    }
}

/// Acesa com o dourado que o jogo usa para marcar itens.
fn goal_dot(painter: &Painter, center: Pos2, on: bool, hover: bool, on_white: bool) {
    let orange = rgb(255, 150, 20);
    if on {
        haze(painter, center, Vec2::splat(19.0), orange.gamma_multiply(0.75));
        painter.circle(center, 8.5, rgb(255, 238, 140), Stroke::new(2.0, orange));
        painter.circle_stroke(center, 4.0, Stroke::new(1.2, orange));
    } else {
        let edge = match (hover, on_white) {
            (true, _) => orange,
            (_, true) => DARK_TEXT,
            _ => STEEL,
        };
        painter.circle(center, 8.0, rgb(8, 14, 22), Stroke::new(1.8, edge));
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

/// Barra de rolagem azul; devolve a nova posição quando é arrastada.
pub fn scroll_bar(ui: &mut Ui, rect: Rect, offset: f32, content: f32) -> Option<f32> {
    ui.painter().rect_filled(rect.expand(1.5), 10, rgb(5, 7, 16));
    let hidden = content - rect.height();
    if hidden <= 0.5 {
        return None;
    }
    let length = (rect.height() * rect.height() / content).max(56.0);
    let travel = rect.height() - length;
    let top = rect.top() + travel * (offset / hidden).clamp(0.0, 1.0);
    let handle = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), length));
    let response = ui.interact(handle, Id::unique("rolagem"), Sense::drag());
    let light = if response.hovered() || response.dragged() {
        rgb(110, 200, 255)
    } else {
        rgb(66, 165, 245)
    };
    let dark = rgb(30, 84, 124);
    let painter = ui.painter();
    let round = rect.width() / 2.0;
    painter.circle_filled(pos2(handle.center().x, handle.top() + round), round, light);
    painter.circle_filled(pos2(handle.center().x, handle.bottom() - round), round, dark);
    let middle = handle.shrink2(vec2(0.0, round));
    gradient(painter, middle, 0.0, &[(0.0, light), (0.6, dark), (1.0, dark)], None);
    let ink = rgb(5, 12, 24);
    chevron(painter, handle.center_top() + vec2(0.0, 9.0), vec2(4.5, -2.5), ink);
    chevron(painter, handle.center_bottom() - vec2(0.0, 9.0), vec2(4.5, 2.5), ink);
    response
        .dragged()
        .then(|| (offset + response.drag_delta().y * hidden / travel.max(1.0)).clamp(0.0, hidden))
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
        let _ = ctx.run_ui(input, |ui| draw(ui));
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

    #[test]
    fn slider_follows_the_mouse() {
        let (ctx, mut value) = (egui::Context::default(), 0.0);
        click(&ctx, pos2(120.0, 13.0), |ui| {
            slider(ui, &mut value, "Volume");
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
        for (x, expected) in [(100.0, "tocar"), (732.0, "tirar"), (776.0, "gol")] {
            let (ctx, mut got) = (egui::Context::default(), "");
            click(&ctx, pos2(x, 18.0), |ui| match song_row(ui, "a", false, false) {
                Some(RowAction::Play) => got = "tocar",
                Some(RowAction::Remove) => got = "tirar",
                Some(RowAction::ToggleGoal) => got = "gol",
                None => {}
            });
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn clicking_a_tab_selects_it() {
        let (ctx, mut tab) = (egui::Context::default(), 0);
        let row = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 35.0));
        click(&ctx, pos2(430.0, 17.0), |ui| tab = tabs(ui, row, &["AAA", "BBB"], tab));
        assert_eq!(tab, 1);
    }
}
