//! Icons: the React build's inline Lucide paths (ISC licence), 24-unit grid, 1.75 stroke,
//! round caps and joins. The path data is parsed once into polylines and stroked with egui,
//! so icons stay sharp at any size and take the text colour like `currentColor`.

use std::collections::HashMap;
use std::sync::LazyLock;

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Plus,
    Check,
    Undo,
    Trash,
    X,
    History,
    Store,
    Database,
    Sun,
    Moon,
    Download,
    Search,
    ChevronDown,
    Pencil,
    Folder,
    FileText,
    Braces,
    Upload,
    Restore,
    External,
    Gear,
    Refresh,
    ChevronLeft,
    ChevronRight,
    Calendar,
    Clock,
    List,
    Grid,
    Tag,
    Eye,
    EyeOff,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Icon::Plus => "M12 5v14M5 12h14",
            Icon::Calendar => "M8 2v4M16 2v4M3 10h18M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
            Icon::Clock => "M12 6v6l4 2M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0z",
            Icon::Check => "M20 6 9 17l-5-5",
            Icon::Eye => "M2.06 12.35a1 1 0 0 1 0-.7 10.75 10.75 0 0 1 19.88 0 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-19.88 0M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
            Icon::EyeOff => "M10.73 5.08a10.74 10.74 0 0 1 11.2 6.57 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-1.44 2.49M14.08 14.16a3 3 0 0 1-4.24-4.24M17.48 17.5a10.75 10.75 0 0 1-15.42-5.15 1 1 0 0 1 0-.7 10.75 10.75 0 0 1 4.45-5.14M2 2l20 20",
            Icon::List => "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
            Icon::Grid => "M4 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM15 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM15 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1zM4 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z",
            Icon::Tag => "M12.59 2.59A2 2 0 0 0 11.17 2H4a2 2 0 0 0-2 2v7.17a2 2 0 0 0 .59 1.42l8.7 8.7a2.43 2.43 0 0 0 3.42 0l6.58-6.58a2.43 2.43 0 0 0 0-3.42zM7.5 7.5h.01",
            Icon::Undo => "M3 7v6h6M21 17a9 9 0 0 0-15-6.7L3 13",
            Icon::Trash => "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
            Icon::X => "M18 6 6 18M6 6l12 12",
            Icon::History => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2",
            Icon::Store => "M3 9 4.5 4h15L21 9M3 9v11a1 1 0 0 0 1 1h16a1 1 0 0 0 1-1V9M3 9h18M9 21v-6h6v6",
            Icon::Database => "M3 5c0 1.66 4 3 9 3s9-1.34 9-3-4-3-9-3-9 1.34-9 3zM3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5M3 12c0 1.66 4 3 9 3s9-1.34 9-3",
            Icon::Sun => "M12 3v1M12 20v1M4.22 4.22l.71.71M19.07 19.07l.71.71M3 12h1M20 12h1M4.22 19.78l.71-.71M19.07 4.93l.71-.71M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0z",
            Icon::Moon => "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z",
            Icon::Download => "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3",
            Icon::Search => "M21 21l-4.3-4.3M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0z",
            Icon::ChevronDown => "m6 9 6 6 6-6",
            Icon::Pencil => "M17 3a2.85 2.85 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z",
            Icon::Folder => "M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z",
            Icon::FileText => "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M8 13h8M8 17h8",
            Icon::Braces => "M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5a2 2 0 0 0 2 2h1M16 21h1a2 2 0 0 0 2-2v-5a2 2 0 0 1 2-2 2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1",
            Icon::Upload => "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12",
            Icon::Restore => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5",
            Icon::External => "M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
            Icon::Gear => "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
            Icon::Refresh => "M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8M21 3v5h-5",
            Icon::ChevronLeft => "m15 18-6-6 6-6",
            Icon::ChevronRight => "m9 18 6-6-6-6",
        }
    }
}

/// A sub-path in grid units, and whether it is closed.
type Poly = (Vec<Pos2>, bool);

static CACHE: LazyLock<std::sync::Mutex<HashMap<Icon, std::sync::Arc<Vec<Poly>>>>> = LazyLock::new(Default::default);

fn polys(icon: Icon) -> std::sync::Arc<Vec<Poly>> {
    let mut c = CACHE.lock().unwrap();
    c.entry(icon).or_insert_with(|| std::sync::Arc::new(parse(icon.path()))).clone()
}

/// Paints `icon` centred in a `size`×`size` box.
pub fn paint(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    paint_rotated(painter, center, size, icon, color, 0.0);
}

/// Same, turned by `angle` radians about its centre (the refresh icon while it spins).
pub fn paint_rotated(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, angle: f32) {
    let k = size / 24.0;
    let w = 1.75 * k;
    let stroke = Stroke::new(w, color);
    let rot = egui::emath::Rot2::from_angle(angle);
    for (pts, closed) in polys(icon).iter() {
        let p: Vec<Pos2> = pts.iter().map(|q| center + rot * ((q.to_vec2() - vec2(12.0, 12.0)) * k)).collect();
        if p.len() < 2 {
            continue;
        }
        if *closed {
            painter.add(Shape::closed_line(p, stroke));
        } else {
            // Round caps.
            painter.circle_filled(p[0], w / 2.0, color);
            painter.circle_filled(*p.last().unwrap(), w / 2.0, color);
            painter.add(Shape::line(p, stroke));
        }
    }
}

// ── SVG path data → polylines ───────────────────────────────────────────────

fn parse(d: &str) -> Vec<Poly> {
    let toks = tokenize(d);
    let mut out: Vec<Poly> = vec![];
    let mut cur: Vec<Pos2> = vec![];
    let mut p = pos2(0.0, 0.0);
    let mut start = p;
    let mut last_ctrl: Option<Pos2> = None;
    let mut i = 0;
    let mut cmd = 'M';
    let num = |i: &mut usize| -> f32 {
        let v = match toks.get(*i) {
            Some(Tok::Num(n)) => *n,
            _ => 0.0,
        };
        *i += 1;
        v
    };
    let flush = |cur: &mut Vec<Pos2>, out: &mut Vec<Poly>, closed: bool| {
        if cur.len() > 1 {
            out.push((std::mem::take(cur), closed));
        } else {
            cur.clear();
        }
    };
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
            if c == 'z' || c == 'Z' {
                flush(&mut cur, &mut out, true);
                p = start;
                last_ctrl = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { p.to_vec2() } else { egui::Vec2::ZERO };
        match cmd.to_ascii_uppercase() {
            'M' => {
                flush(&mut cur, &mut out, false);
                let (x, y) = (num(&mut i), num(&mut i));
                p = pos2(x, y) + base;
                start = p;
                cur.push(p);
                // Further pairs are line-tos.
                cmd = if rel { 'l' } else { 'L' };
                last_ctrl = None;
            }
            'L' => {
                let (x, y) = (num(&mut i), num(&mut i));
                p = pos2(x, y) + base;
                cur.push(p);
                last_ctrl = None;
            }
            'H' => {
                let x = num(&mut i);
                p = pos2(if rel { p.x + x } else { x }, p.y);
                cur.push(p);
                last_ctrl = None;
            }
            'V' => {
                let y = num(&mut i);
                p = pos2(p.x, if rel { p.y + y } else { y });
                cur.push(p);
                last_ctrl = None;
            }
            'C' => {
                let c1 = pos2(num(&mut i), num(&mut i)) + base;
                let c2 = pos2(num(&mut i), num(&mut i)) + base;
                let e = pos2(num(&mut i), num(&mut i)) + base;
                cubic(&mut cur, p, c1, c2, e);
                last_ctrl = Some(c2);
                p = e;
            }
            'S' => {
                let c1 = last_ctrl.map(|c| p + (p - c)).unwrap_or(p);
                let c2 = pos2(num(&mut i), num(&mut i)) + base;
                let e = pos2(num(&mut i), num(&mut i)) + base;
                cubic(&mut cur, p, c1, c2, e);
                last_ctrl = Some(c2);
                p = e;
            }
            'A' => {
                let (rx, ry, rot) = (num(&mut i), num(&mut i), num(&mut i));
                let (large, sweep) = (num(&mut i) != 0.0, num(&mut i) != 0.0);
                let e = pos2(num(&mut i), num(&mut i)) + base;
                arc(&mut cur, p, rx, ry, rot, large, sweep, e);
                p = e;
                last_ctrl = None;
            }
            _ => {
                i += 1;
            }
        }
    }
    flush(&mut cur, &mut out, false);
    out
}

#[derive(Clone, Copy, Debug)]
enum Tok {
    Cmd(char),
    Num(f32),
}

fn tokenize(d: &str) -> Vec<Tok> {
    let mut out = vec![];
    let b = d.as_bytes();
    let mut i = 0;
    // Arc flags are single digits that may be written without separators ("0 1 1-2 2" or "011").
    let mut arc_arg = 0usize;
    let mut in_arc = false;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() {
            out.push(Tok::Cmd(c));
            in_arc = c == 'a' || c == 'A';
            arc_arg = 0;
            i += 1;
        } else if c == '-' || c == '.' || c.is_ascii_digit() {
            let flag = in_arc && (arc_arg % 7 == 3 || arc_arg % 7 == 4);
            let start = i;
            if flag {
                i += 1;
            } else {
                i += 1;
                let mut dot = c == '.';
                while i < b.len() {
                    let ch = b[i] as char;
                    if ch.is_ascii_digit() {
                        i += 1;
                    } else if ch == '.' && !dot {
                        dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            out.push(Tok::Num(d[start..i].parse().unwrap_or(0.0)));
            arc_arg += 1;
        } else {
            i += 1;
        }
    }
    out
}

fn cubic(out: &mut Vec<Pos2>, p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2) {
    let n = 12;
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let v = p0.to_vec2() * (u * u * u) + c1.to_vec2() * (3.0 * u * u * t) + c2.to_vec2() * (3.0 * u * t * t) + p3.to_vec2() * (t * t * t);
        out.push(v.to_pos2());
    }
}

/// SVG elliptical arc (endpoint parameterization, SVG 1.1 F.6.5).
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Pos2>, p0: Pos2, mut rx: f32, mut ry: f32, rot_deg: f32, large: bool, sweep: bool, p1: Pos2) {
    if rx == 0.0 || ry == 0.0 || p0 == p1 {
        out.push(p1);
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    let phi = rot_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx = (p0.x - p1.x) / 2.0;
    let dy = (p0.y - p1.y) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let cx = cos * cx1 - sin * cy1 + (p0.x + p1.x) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (p0.y + p1.y) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let d = (ux * vx + uy * vy) / ((ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt());
        let a = d.clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            -a
        } else {
            a
        }
    };
    let t1 = ang(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = ang((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let n = ((dt.abs() / std::f32::consts::TAU) * 48.0).ceil().max(4.0) as usize;
    for k in 1..=n {
        let t = t1 + dt * k as f32 / n as f32;
        let (s, c) = t.sin_cos();
        out.push(pos2(cos * rx * c - sin * ry * s + cx, sin * rx * c + cos * ry * s + cy));
    }
}

// ── Logo ────────────────────────────────────────────────────────────────────

/// The PMCET mark: 3×3 rounded squares, navy / blue-teal / amber (pmcet-logo.svg).
pub fn logo(painter: &Painter, rect: Rect) {
    let k = rect.width() / 256.0;
    let lerp = |a: Color32, b: Color32, t: f32| super::theme::lerp(a, b, t);
    let navy = (Color32::from_rgb(0x1e, 0x29, 0x3b), Color32::from_rgb(0x0b, 0x12, 0x20));
    let flow = (Color32::from_rgb(0x25, 0x63, 0xeb), Color32::from_rgb(0x0e, 0xa5, 0xa0));
    let amber = (Color32::from_rgb(0xfb, 0xbf, 0x24), Color32::from_rgb(0xf5, 0x9e, 0x0b));
    for r in 0..3 {
        for c in 0..3 {
            let x = 16.0 + c as f32 * 80.0;
            let y = 16.0 + r as f32 * 80.0;
            let cell = Rect::from_min_size(rect.min + vec2(x, y) * k, vec2(64.0, 64.0) * k);
            let kind = if r == 2 && c == 2 {
                2
            } else if r >= 1 && c >= 1 {
                1
            } else {
                0
            };
            let color_at = move |p: Pos2| -> Color32 {
                match kind {
                    // objectBoundingBox gradients, top-left → bottom-right of the square.
                    0 | 2 => {
                        let (a, b) = if kind == 0 { navy } else { amber };
                        let t = ((p.x - cell.left()) + (p.y - cell.top())) / (cell.width() + cell.height());
                        lerp(a, b, t)
                    }
                    // userSpaceOnUse from (96,96) to (240,240) across the whole mark.
                    _ => {
                        let u = (p - rect.min) / k;
                        let t = ((u.x - 96.0) + (u.y - 96.0)) / 288.0;
                        lerp(flow.0, flow.1, t)
                    }
                }
            };
            super::paint::rounded_mesh(painter, cell, 16.0 * k, &color_at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_inside_the_grid() {
        for icon in [
            Icon::Plus,
            Icon::Check,
            Icon::Undo,
            Icon::Trash,
            Icon::X,
            Icon::History,
            Icon::Store,
            Icon::Database,
            Icon::Sun,
            Icon::Moon,
            Icon::Download,
            Icon::Search,
            Icon::ChevronDown,
            Icon::Pencil,
            Icon::Folder,
            Icon::FileText,
            Icon::Braces,
            Icon::Upload,
            Icon::Restore,
            Icon::External,
        ] {
            let p = parse(icon.path());
            assert!(!p.is_empty(), "{icon:?}");
            for (pts, _) in &p {
                for q in pts {
                    assert!(q.x > -0.5 && q.x < 24.5 && q.y > -0.5 && q.y < 24.5, "{icon:?} {q:?}");
                }
            }
        }
    }
}
