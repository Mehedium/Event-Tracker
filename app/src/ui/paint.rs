//! Painting helpers for the CSS effects the React build used: the static colour field
//! behind the window, the frosted main panel, glass surfaces (tint + sheen + rim + shadow)
//! and gradient-filled rounded rects. All meshes are built from plain vertex colours, so
//! there's no shader and no per-frame cost beyond the vertices.

use std::sync::Arc;

use egui::epaint::{Mesh, Shadow, Vertex, WHITE_UV};
use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke};

use super::theme::{self, over, rgba, t};

/// Outline of a rounded rect, clockwise from the top-left arc.
fn outline(rect: Rect, r: f32) -> Vec<Pos2> {
    outline_segs(rect, r, arc_segs(r))
}

fn arc_segs(r: f32) -> usize {
    ((r * 0.75).ceil() as usize).clamp(2, 12)
}

/// Same, with a fixed number of segments per corner (rings need both edges to match point for point).
fn outline_segs(rect: Rect, r: f32, segs: usize) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let mut pts = Vec::with_capacity(4 * (segs + 1));
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * std::f32::consts::PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 0.5 * std::f32::consts::PI),
    ];
    for (c, a0) in corners {
        for k in 0..=segs {
            let a = a0 + std::f32::consts::FRAC_PI_2 * k as f32 / segs as f32;
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts
}

fn vtx(pos: Pos2, color: Color32) -> Vertex {
    Vertex { pos, uv: WHITE_UV, color }
}

/// A rounded rect whose fill colour varies with position, anti-aliased by a 1 px feather.
pub fn rounded_mesh(painter: &Painter, rect: Rect, r: f32, color_at: &dyn Fn(Pos2) -> Color32) {
    painter.add(rounded_mesh_shape(painter.pixels_per_point(), rect, r, color_at));
}

pub fn rounded_mesh_shape(ppp: f32, rect: Rect, r: f32, color_at: &dyn Fn(Pos2) -> Color32) -> Shape {
    let feather = 1.0 / ppp;
    let inner = rect.shrink(feather / 2.0);
    let pts = outline(inner, (r - feather / 2.0).max(0.0));
    let c = inner.center();
    let mut m = Mesh::default();
    m.vertices.push(vtx(c, color_at(c)));
    let n = pts.len() as u32;
    for (i, p) in pts.iter().enumerate() {
        m.vertices.push(vtx(*p, color_at(*p)));
        let prev = pts[(i + pts.len() - 1) % pts.len()];
        let next = pts[(i + 1) % pts.len()];
        let tangent = (next - prev).normalized();
        let normal = vec2(tangent.y, -tangent.x);
        m.vertices.push(vtx(*p + normal * feather, Color32::TRANSPARENT));
    }
    for i in 0..n {
        let a = 1 + 2 * i;
        let b = 1 + 2 * ((i + 1) % n);
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b + 1);
        m.add_triangle(a, b + 1, b);
    }
    Shape::mesh(m)
}

/// A 1 px ring just inside a rounded rect whose colour varies with position (the glass rim).
pub fn rounded_ring_shape(ppp: f32, rect: Rect, r: f32, color_at: &dyn Fn(Pos2) -> Color32) -> Shape {
    let px = 1.0 / ppp;
    // Both edges need the same point count, or the ring twists: thick in places, gone in others.
    let segs = arc_segs(r);
    let outer = outline_segs(rect, r, segs);
    let inner = outline_segs(rect.shrink(1.0), (r - 1.0).max(0.0), segs);
    let n = outer.len().min(inner.len());
    let mut m = Mesh::default();
    for i in 0..n {
        let col = color_at(outer[i]);
        // Outer feather, ring, inner feather.
        let prev = outer[(i + n - 1) % n];
        let next = outer[(i + 1) % n];
        let tangent = (next - prev).normalized();
        let normal = vec2(tangent.y, -tangent.x);
        m.vertices.push(vtx(outer[i] + normal * (px * 0.5), Color32::TRANSPARENT));
        m.vertices.push(vtx(outer[i] - normal * (px * 0.5), col));
        m.vertices.push(vtx(inner[i] + normal * (px * 0.5), col));
        m.vertices.push(vtx(inner[i] - normal * (px * 0.5), Color32::TRANSPARENT));
    }
    let n = n as u32;
    for i in 0..n {
        let a = 4 * i;
        let b = 4 * ((i + 1) % n);
        for k in 0..3 {
            m.add_triangle(a + k, a + k + 1, b + k + 1);
            m.add_triangle(a + k, b + k + 1, b + k);
        }
    }
    Shape::mesh(m)
}

/// A CSS box-shadow (`offset`, `blur`, negative `spread` shrinks), drawn below a surface.
pub fn shadow(painter: &Painter, rect: Rect, r: f32, dy: f32, blur: f32, spread: f32, color: Color32) {
    painter.add(shadow_shape(rect, r, dy, blur, spread, color));
}

pub fn shadow_shape(rect: Rect, r: f32, dy: f32, blur: f32, spread: f32, color: Color32) -> Shape {
    let base = rect.translate(vec2(0.0, dy)).expand(spread);
    // egui's blur width spans the whole fade; CSS blur is about half of that on each side.
    let s = Shadow { offset: [0, 0], blur: (blur * 1.6).round().clamp(0.0, 255.0) as u8, spread: 0, color };
    Shape::from(s.as_shape(base, CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)))
}

// ── The colour field behind the window (app.css `.shell.canvas`) ───────────

struct Radial {
    rx: f32,
    ry: f32,
    cx: f32,
    cy: f32,
    rgb: (u8, u8, u8),
    strong: bool,
}

const BLOBS: [Radial; 7] = [
    Radial { rx: 0.42, ry: 0.60, cx: 0.0, cy: 0.0, rgb: (29, 78, 216), strong: true },
    Radial { rx: 0.38, ry: 0.55, cx: 0.34, cy: 0.0, rgb: (109, 40, 217), strong: false },
    Radial { rx: 0.40, ry: 0.55, cx: 0.72, cy: 0.0, rgb: (190, 24, 93), strong: false },
    Radial { rx: 0.42, ry: 0.60, cx: 1.0, cy: 0.18, rgb: (194, 65, 12), strong: false },
    Radial { rx: 0.45, ry: 0.60, cx: 1.0, cy: 1.0, rgb: (4, 120, 87), strong: true },
    Radial { rx: 0.40, ry: 0.55, cx: 0.45, cy: 1.0, rgb: (15, 118, 110), strong: false },
    Radial { rx: 0.40, ry: 0.55, cx: 0.0, cy: 1.0, rgb: (3, 105, 161), strong: true },
];

/// Colour of the field at `p` inside a window of size `size`.
fn field(p: Pos2, size: egui::Vec2) -> Color32 {
    let k = t();
    let mut c = k.bg_canvas;
    // Bottom layer: linear-gradient(135deg, blue .06, red .05 50%, green .06).
    let len = (size.x + size.y) * std::f32::consts::FRAC_1_SQRT_2;
    let d = ((p.x - size.x / 2.0) + (p.y - size.y / 2.0)) * std::f32::consts::FRAC_1_SQRT_2;
    let u = (0.5 + d / len).clamp(0.0, 1.0);
    let (a, b, w) = if u < 0.5 {
        (rgba(37, 99, 235, 0.06), rgba(220, 38, 38, 0.05), u / 0.5)
    } else {
        (rgba(220, 38, 38, 0.05), rgba(21, 128, 61, 0.06), (u - 0.5) / 0.5)
    };
    c = over(theme::lerp(a, b, w), c);
    // Radial blobs, last listed at the bottom.
    for r in BLOBS.iter().rev() {
        let dx = (p.x - r.cx * size.x) / (r.rx * size.x);
        let dy = (p.y - r.cy * size.y) / (r.ry * size.y);
        let dist = (dx * dx + dy * dy).sqrt();
        if dist >= 0.7 {
            continue;
        }
        let a = if r.strong { k.mesh_a } else { k.mesh_b } * (1.0 - dist / 0.7);
        c = over(rgba(r.rgb.0, r.rgb.1, r.rgb.2, a), c);
    }
    c
}

/// `backdrop-filter: saturate(s)` on an opaque colour.
fn saturate(c: Color32, s: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied().map(|x| x as f32);
    let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let f = |x: f32| (l + (x - l) * s).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(r), f(g), f(b))
}

/// The window background plus the frosted main panel, cached per size and theme.
#[derive(Default)]
pub struct Backdrop {
    key: Option<(u32, u32, bool, u32, u32, u32, u32)>,
    canvas: Option<Arc<Mesh>>,
    panel: Option<Arc<Mesh>>,
}

impl Backdrop {
    /// `screen`: the whole window; `panel`: the main panel's rect (radius 12).
    pub fn paint(&mut self, painter: &Painter, screen: Rect, panel: Rect) {
        let key = (
            screen.width() as u32,
            screen.height() as u32,
            theme::dark(),
            panel.left() as u32,
            panel.top() as u32,
            panel.width() as u32,
            panel.height() as u32,
        );
        if self.key != Some(key) {
            self.key = Some(key);
            self.canvas = Some(Arc::new(grid(screen, 48, 32, &|p| field(p - screen.min.to_vec2(), screen.size()))));
            let tint = t().panel_tint;
            let panel_mesh = grid(panel, 40, 26, &|p| over(tint, saturate(field(p - screen.min.to_vec2(), screen.size()), 1.5)));
            self.panel = Some(Arc::new(panel_mesh));
        }
        if let Some(m) = &self.canvas {
            painter.add(Shape::mesh(m.clone()));
        }
        // shadow-sheet: 1 px outline + soft drop.
        let k = t();
        let dark = theme::dark();
        shadow(painter, panel, 12.0, 8.0, 24.0, -10.0, if dark { rgba(0, 0, 0, 0.6) } else { k.shadow(0.16) });
        if let Some(m) = &self.panel {
            painter.add(Shape::mesh(m.clone()));
        }
        // Round the panel's corners: cover the square corners with the field's colour.
        let r = 12.0;
        for (corner, center, a0) in [
            (panel.left_top(), panel.left_top() + vec2(r, r), std::f32::consts::PI),
            (panel.right_top(), panel.right_top() + vec2(-r, r), 1.5 * std::f32::consts::PI),
            (panel.right_bottom(), panel.right_bottom() + vec2(-r, -r), 0.0),
            (panel.left_bottom(), panel.left_bottom() + vec2(r, -r), 0.5 * std::f32::consts::PI),
        ] {
            let col = field(corner - screen.min.to_vec2(), screen.size());
            corner_patch(painter, corner, center, r, a0, col);
        }
        let ring = if dark { rgba(255, 255, 255, 0.05) } else { k.shadow(0.07) };
        painter.rect_stroke(panel, CornerRadius::same(12), Stroke::new(1.0, ring), egui::StrokeKind::Outside);
        // glass-highlight: inset top line + faint inset ring.
        let top = if dark { rgba(255, 255, 255, 0.07) } else { rgba(255, 255, 255, 0.85) };
        painter.hline((panel.left() + r)..=(panel.right() - r), panel.top() + 0.5, Stroke::new(1.0, top));
        let inset = if dark { rgba(255, 255, 255, 0.02) } else { k.shadow(0.035) };
        painter.rect_stroke(panel, CornerRadius::same(12), Stroke::new(1.0, inset), egui::StrokeKind::Inside);
    }
}

fn grid(rect: Rect, cols: usize, rows: usize, color_at: &dyn Fn(Pos2) -> Color32) -> Mesh {
    let mut m = Mesh::default();
    for j in 0..=rows {
        for i in 0..=cols {
            let p = pos2(rect.left() + rect.width() * i as f32 / cols as f32, rect.top() + rect.height() * j as f32 / rows as f32);
            m.vertices.push(vtx(p, color_at(p)));
        }
    }
    let w = (cols + 1) as u32;
    for j in 0..rows as u32 {
        for i in 0..cols as u32 {
            let a = j * w + i;
            m.add_triangle(a, a + 1, a + w + 1);
            m.add_triangle(a, a + w + 1, a + w);
        }
    }
    m
}

/// Fills the square corner of a panel outside its rounded arc with `col`, feathered.
fn corner_patch(painter: &Painter, corner: Pos2, center: Pos2, r: f32, a0: f32, col: Color32) {
    let feather = 1.0 / painter.pixels_per_point();
    let segs = 10;
    let mut m = Mesh::default();
    m.vertices.push(vtx(corner, col));
    for k in 0..=segs {
        let a = a0 + std::f32::consts::FRAC_PI_2 * k as f32 / segs as f32;
        let dir = vec2(a.cos(), a.sin());
        m.vertices.push(vtx(center + dir * (r + feather * 0.5), col));
        m.vertices.push(vtx(center + dir * (r - feather * 0.5), Color32::TRANSPARENT));
    }
    for k in 0..segs as u32 {
        let a = 1 + 2 * k;
        let b = a + 2;
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b + 1);
        m.add_triangle(a, b + 1, b);
    }
    painter.add(Shape::mesh(m));
}

// ── Glass surfaces ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glass {
    /// `.modal.glass-strong`: over the scrim, shadow-4.
    Modal,
    /// `.menu.popover.glass-strong`: shadow-3.
    Menu,
    /// `.toast` / `.batchbar` `.glass-strong`: glass-shadow.
    Toast,
}

/// What a frosted surface sees behind it, roughly: the main panel over the canvas.
fn behind(kind: Glass) -> Color32 {
    let k = t();
    let base = over(k.panel_tint, saturate(k.bg_canvas, 1.5));
    if kind == Glass::Modal {
        over(k.scrim, base)
    } else {
        base
    }
}

/// Paints a glass surface: drop shadow, tint, top sheen and the specular rim.
pub fn glass(painter: &Painter, rect: Rect, r: f32, kind: Glass, opacity: f32) {
    painter.add(Shape::Vec(glass_shapes(painter.pixels_per_point(), rect, r, kind, opacity)));
}

pub fn glass_shapes(ppp: f32, rect: Rect, r: f32, kind: Glass, opacity: f32) -> Vec<Shape> {
    let mut out = Vec::with_capacity(4);
    let k = t();
    let dark = theme::dark();
    let o = |c: Color32| theme::fade(c, opacity);
    match kind {
        Glass::Modal => {
            if dark {
                out.push(shadow_shape(rect, r, 8.0, 20.0, 0.0, o(rgba(0, 0, 0, 0.35))));
                out.push(shadow_shape(rect, r, 32.0, 80.0, -16.0, o(rgba(0, 0, 0, 0.75))));
            } else {
                out.push(shadow_shape(rect, r, 4.0, 12.0, 0.0, o(k.shadow(0.08))));
                out.push(shadow_shape(rect, r, 28.0, 70.0, -14.0, o(k.shadow(0.28))));
            }
        }
        Glass::Menu => {
            if dark {
                out.push(shadow_shape(rect, r, 4.0, 10.0, 0.0, o(rgba(0, 0, 0, 0.30))));
                out.push(shadow_shape(rect, r, 18.0, 40.0, -10.0, o(rgba(0, 0, 0, 0.60))));
            } else {
                out.push(shadow_shape(rect, r, 2.0, 6.0, 0.0, o(k.shadow(0.06))));
                out.push(shadow_shape(rect, r, 16.0, 36.0, -8.0, o(k.shadow(0.18))));
            }
        }
        Glass::Toast => {
            if dark {
                out.push(shadow_shape(rect, r, 1.0, 1.0, 0.0, o(rgba(0, 0, 0, 0.25))));
                out.push(shadow_shape(rect, r, 16.0, 48.0, -12.0, o(rgba(0, 0, 0, 0.55))));
            } else {
                out.push(shadow_shape(rect, r, 1.0, 2.0, 0.0, o(k.shadow(0.06))));
                out.push(shadow_shape(rect, r, 14.0, 40.0, -12.0, o(k.shadow(0.20))));
            }
        }
    }
    let tint = if kind == Glass::Modal { k.modal_tint } else { k.glass_strong };
    let fill = over(tint, behind(kind));
    let [s0, s1, s2] = k.sheen;
    let (top, h) = (rect.top(), rect.height().max(1.0));
    let mid = if dark { 0.38 } else { 0.40 };
    out.push(rounded_mesh_shape(ppp, rect, r, &|p: Pos2| {
        let y = ((p.y - top) / h).clamp(0.0, 1.0);
        let a = if y < mid { s0 + (s1 - s0) * y / mid } else { s1 + (s2 - s1) * (y - mid) / (1.0 - mid) };
        o(over(rgba(255, 255, 255, a), fill))
    }));
    // Rim (--glass-rim, 165deg ≈ top to bottom).
    out.push(rounded_ring_shape(ppp, rect, r, &|p: Pos2| {
        let y = ((p.y - top) / h).clamp(0.0, 1.0);
        let c = if dark {
            let stops = [(0.0, 0.18), (0.25, 0.10), (0.55, 0.07), (0.85, 0.08), (1.0, 0.10)];
            rgba(255, 255, 255, piecewise(&stops, y))
        } else if y < 0.6 {
            let stops = [(0.0, 0.95), (0.25, 0.55), (0.6, 0.25)];
            rgba(255, 255, 255, piecewise(&stops, y))
        } else {
            theme::lerp(rgba(255, 255, 255, 0.25), k.shadow(0.06), (y - 0.6) / 0.4)
        };
        o(c)
    }));
    out
}

// ── Neumorphic surfaces ─────────────────────────────────────────────────────
//
// Soft extruded shapes lit from the top left: a light shadow up-left, a dark one down-right,
// on a fill close to the panel's own colour. Each level of the UI has its own shadow system so
// the layers read apart: rows are wide and soft, the things inside them small and crisp.

/// The neumorphic palette for the current theme: (fill, light shadow, dark shadow).
pub fn neu_colors() -> (Color32, Color32, Color32) {
    if theme::dark() {
        (rgba(24, 25, 32, 0.92), rgba(255, 255, 255, 0.055), rgba(0, 0, 0, 0.62))
    } else {
        (rgba(243, 244, 248, 0.94), rgba(255, 255, 255, 1.0), rgba(118, 128, 158, 0.34))
    }
}

/// A CSS box-shadow with an x and y offset.
fn shadow_off(rect: Rect, r: f32, off: egui::Vec2, blur: f32, spread: f32, color: Color32) -> Shape {
    let base = rect.translate(off).expand(spread);
    let s = Shadow { offset: [0, 0], blur: (blur * 1.6).round().clamp(0.0, 255.0) as u8, spread: 0, color };
    Shape::from(s.as_shape(base, CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)))
}

/// The pair of outer shadows that lift a shape: `d` px apart diagonally, `blur` soft, `k` strength.
pub fn neu_lift(painter: &Painter, rect: Rect, r: f32, d: f32, blur: f32, k: f32) {
    if k <= 0.0 {
        return;
    }
    let (_, light, dark) = neu_colors();
    painter.add(shadow_off(rect, r, vec2(-d, -d), blur, 0.0, theme::fade(light, k)));
    painter.add(shadow_off(rect, r, vec2(d, d), blur, 0.0, theme::fade(dark, k)));
}

/// Inner shadows (a shape pressed into the surface): dark along the top-left inside edge,
/// light along the bottom-right, `depth` px deep, `k` strength.
pub fn neu_hollow(painter: &Painter, rect: Rect, r: f32, depth: f32, k: f32) {
    hollow(painter, rect, r, depth, k, true);
}

/// Inner shadows the same depth on every side (no light direction): for a container whose
/// contents must look centred, such as the tab groove. Any directional light there makes one
/// edge heavier and the picked tab looks off-centre, however even the gaps are.
pub fn neu_hollow_even(painter: &Painter, rect: Rect, r: f32, depth: f32, k: f32) {
    hollow(painter, rect, r, depth, k, false);
}

fn hollow(painter: &Painter, rect: Rect, r: f32, depth: f32, k: f32, diagonal: bool) {
    if k <= 0.0 {
        return;
    }
    let (_, light, dark) = neu_colors();
    let ppp = painter.pixels_per_point();
    let c = rect.center();
    let (hw, hh) = (rect.width() / 2.0, rect.height() / 2.0);
    let n = depth.round().max(1.0) as usize;
    let mut shapes = Vec::with_capacity(n);
    for i in 0..n {
        let f = 1.0 - i as f32 / n as f32;
        let fall = f.powf(1.6) * k;
        let ri = rect.shrink(i as f32);
        shapes.push(rounded_ring_shape(ppp, ri, (r - i as f32).max(0.0), &|p: Pos2| {
            if !diagonal {
                return theme::fade(dark, 0.9 * fall);
            }
            // -1 at the bottom right, +1 at the top left.
            let s = (-(p.x - c.x) / hw.max(1.0) - (p.y - c.y) / hh.max(1.0)).clamp(-1.0, 1.0);
            if s >= 0.0 {
                theme::fade(dark, (1.5 * s * fall).min(1.0))
            } else {
                theme::fade(light, 0.9 * -s * fall)
            }
        }));
    }
    painter.add(Shape::Vec(shapes));
}

/// A key resting in a groove (the picked tab): one soft shadow centred under it, the same on
/// all four sides, so it reads centred in the groove.
pub fn neu_key(painter: &Painter, rect: Rect, r: f32) {
    let (fill, _, dark) = neu_colors();
    painter.add(shadow_off(rect, r, vec2(0.0, 0.0), 2.5, 0.0, theme::fade(dark, 0.7)));
    painter.rect_filled(rect, CornerRadius::same(r.round().clamp(0.0, 255.0) as u8), theme::with_alpha(fill, 1.0));
}

/// A neumorphic square (Price list grid): a deep, wide lift with a gently domed face (lighter
/// at the top left), rising further under the pointer and sinking flat into a hollow while
/// pressed or open. `hover` and `sunk` 0..1.
pub fn neu_tile(painter: &Painter, rect: Rect, r: f32, hover: f32, sunk: f32) {
    let (fill, light, _) = neu_colors();
    neu_lift(painter, rect, r, 6.0 + 2.0 * hover, 14.0 + 4.0 * hover, 1.0 - sunk);
    let solid = theme::with_alpha(fill, 1.0);
    let top = over(theme::fade(light, if theme::dark() { 0.6 } else { 0.55 } * (1.0 - sunk)), solid);
    let (tl, span) = (rect.left_top(), (rect.width() + rect.height()).max(1.0));
    rounded_mesh(painter, rect, r, &|p: Pos2| theme::lerp(top, solid, (((p.x - tl.x) + (p.y - tl.y)) / span * 1.6).clamp(0.0, 1.0)));
    neu_hollow(painter, rect, r, 7.0, sunk);
}

/// A convex pill in a colour (shop badges): a tight crisp lift, then the colour as a curved
/// face, lighter at the top left and deeper at the bottom right.
pub fn neu_convex(painter: &Painter, rect: Rect, r: f32, face: Color32, deep: Color32) {
    neu_lift(painter, rect, r, 1.5, 2.5, 0.9);
    let (fill, ..) = neu_colors();
    let solid = over(face, theme::with_alpha(fill, 1.0));
    let solid_deep = over(deep, theme::with_alpha(fill, 1.0));
    let (tl, span) = (rect.left_top(), (rect.width() + rect.height()).max(1.0));
    rounded_mesh(painter, rect, r, &|p: Pos2| {
        let u = (((p.x - tl.x) + (p.y - tl.y)) / span).clamp(0.0, 1.0);
        theme::lerp(solid, solid_deep, u)
    });
}

fn piecewise(stops: &[(f32, f32)], x: f32) -> f32 {
    for w in stops.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        }
    }
    stops.last().map(|s| s.1).unwrap_or(0.0)
}
