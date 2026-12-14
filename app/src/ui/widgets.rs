//! Hand-painted controls matching components.css: buttons, toolbar buttons, inputs, the
//! textarea, checkbox, switch, segmented tabs, badges, shop pills, chips and the tooltip.

use std::cell::RefCell;
use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Color32, CornerRadius, FontId, Galley, Id, Key, KeyboardShortcut, Modifiers, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextEdit, Ui, Vec2,
};

use super::icons::{self, Icon};
use super::paint;
use super::theme::{self, dark, fade, font, num, rgba, size, t, with_alpha};

// ── Motion ──────────────────────────────────────────────────────────────────

/// CSS cubic-bezier(x1, y1, x2, y2) at progress `x`.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let i = 1.0 - s;
        3.0 * i * i * s * a + 3.0 * i * s * s * b + s * s * s
    };
    // Solve x(s) = x by bisection (monotonic for valid CSS curves).
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve(y1, y2, (lo + hi) / 2.0)
}

/// --ease-standard
pub fn ease_standard(x: f32) -> f32 {
    bezier(0.2, 0.0, 0.0, 1.0, x)
}
/// --ease-out (motion's [0.16, 1, 0.3, 1])
pub fn ease_out(x: f32) -> f32 {
    bezier(0.16, 1.0, 0.3, 1.0, x)
}
/// --ease-spring
pub fn ease_spring(x: f32) -> f32 {
    bezier(0.34, 1.36, 0.64, 1.0, x)
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub const T_FAST: f32 = 0.14;
pub const T_BASE: f32 = 0.20;
pub const T_INSTANT: f32 = 0.08;

/// A 0→1 float that follows `on` over `secs` with --ease-standard.
pub fn anim(ui: &Ui, id: Id, on: bool, secs: f32) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(id, on, secs, ease_standard)
}

// ── Painting and text helpers ───────────────────────────────────────────────

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn fill(p: &Painter, rect: Rect, r: f32, c: Color32) {
    if c.a() > 0 {
        p.rect_filled(rect, cr(r), c);
    }
}

/// `box-shadow: inset 0 0 0 <w>px c`
pub fn ring(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    if c.a() > 0 {
        p.rect_stroke(rect, cr(r), Stroke::new(w, c), StrokeKind::Inside);
    }
}

/// `box-shadow: 0 0 0 <w>px c` (outside the box)
pub fn halo(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    if c.a() > 0 {
        p.rect_stroke(rect.expand(w / 2.0), cr(r + w / 2.0), Stroke::new(w, c), StrokeKind::Middle);
    }
}

/// `inset 0 1px 0 c`: a 1 px line along the inside top edge, inset by the corner radius.
pub fn top_line(p: &Painter, rect: Rect, r: f32, c: Color32) {
    if c.a() > 0 {
        let k = (r * 0.6).min(rect.width() / 2.0);
        p.hline((rect.left() + k)..=(rect.right() - k), rect.top() + 0.5, Stroke::new(1.0, c));
    }
}

pub fn text(ui: &Ui, s: &str, f: FontId, c: Color32) -> Arc<Galley> {
    ui.painter().layout_no_wrap(s.to_owned(), f, c)
}

/// One line, cut with "…" to fit `max_w` (`text-overflow: ellipsis`).
pub fn trunc(ui: &Ui, s: &str, f: FontId, c: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Wrapped text, at most `rows` rows (0 = any), with a CSS-like line height.
pub fn wrapped(ui: &Ui, s: &str, f: FontId, c: Color32, max_w: f32, rows: usize, line_h: Option<f32>) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let mut fmt = egui::TextFormat::simple(f, c);
    fmt.line_height = line_h;
    job.append(s, 0.0, fmt);
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: if rows == 0 { usize::MAX } else { rows }, break_anywhere: false, overflow_character: Some('…') };
    job.wrap.break_anywhere = false;
    ui.painter().layout_job(job)
}

/// Paints a galley so its box is centred on `center`.
pub fn put_center(p: &Painter, g: &Arc<Galley>, center: Pos2, c: Color32) {
    let pos = center - g.size() / 2.0;
    p.galley(pos2(pos.x.round(), pos.y.round()), g.clone(), c);
}

/// Paints a galley left-aligned at `x`, vertically centred on `cy`.
pub fn put_left(p: &Painter, g: &Arc<Galley>, x: f32, cy: f32, c: Color32) {
    p.galley(pos2(x.round(), (cy - g.size().y / 2.0).round()), g.clone(), c);
}

pub fn icon(p: &Painter, center: Pos2, sz: f32, i: Icon, c: Color32) {
    icons::paint(p, center, sz, i, c);
}

pub fn hex(s: &str) -> Option<Color32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

// ── Tooltip requests ────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct TipReq {
    pub id: Id,
    pub text: String,
    pub kbd: Option<&'static str>,
    pub rect: Rect,
}

thread_local! {
    static TIP: RefCell<Option<TipReq>> = const { RefCell::new(None) };
}

/// Registers a `data-tip` for this frame if the pointer is over `r`.
pub fn tip(r: &Response, text: &str, kbd: Option<&'static str>) {
    // The tooltip text doubles as the accessible name (Tauri used aria-label / data-tip).
    if r.sense.senses_click() {
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), text));
    }
    if r.hovered() || (r.contains_pointer() && !r.sense.senses_click()) {
        TIP.with(|t| *t.borrow_mut() = Some(TipReq { id: r.id, text: text.to_owned(), kbd, rect: r.rect }));
    }
}

pub fn take_tip() -> Option<TipReq> {
    TIP.with(|t| t.borrow_mut().take())
}

// ── Buttons ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Primary,
    Ghost,
    Danger,
    DangerSolid,
    Done,
    /// A marked state in one colour: a soft vertical gradient of it, its ring, its text.
    Tint(Color32),
}

pub struct Btn<'a> {
    label: &'a str,
    icon: Option<(Icon, f32)>,
    kind: Kind,
    small: bool,
    enabled: bool,
    width: Option<f32>,
    max_w: Option<f32>,
    id_salt: Option<Id>,
    fg: Option<Color32>,
    /// Neumorphic: a small raised key; `Kind::Tint` shows it pressed in.
    neu: bool,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str) -> Self {
        Btn { label, icon: None, kind: Kind::Normal, small: false, enabled: true, width: None, max_w: None, id_salt: None, fg: None, neu: false }
    }
    pub fn icon(mut self, i: Icon, sz: f32) -> Self {
        self.icon = Some((i, sz));
        self
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn neu(mut self) -> Self {
        self.neu = true;
        self
    }
    pub fn sm(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn id(mut self, id: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_salt = Some(Id::unique(id));
        self
    }

    pub fn height(&self) -> f32 {
        if self.small {
            26.0
        } else {
            30.0
        }
    }

    fn font(&self) -> FontId {
        let s = if self.small { size::SM } else { size::BASE };
        font(s, if self.kind == Kind::Primary { 600 } else { 500 })
    }

    /// Natural width (padding + icon + gap + label).
    pub fn measure(&self, ui: &Ui) -> f32 {
        self.measure_ctx(ui.ctx())
    }

    pub fn measure_ctx(&self, ctx: &egui::Context) -> f32 {
        if let Some(w) = self.width {
            return w;
        }
        let pad = if self.small { 10.0 } else { 12.0 };
        let mut w = pad * 2.0;
        if let Some((_, sz)) = self.icon {
            w += sz - 4.0; // .btn .icon { margin-inline: -2px }
        }
        if !self.label.is_empty() {
            if self.icon.is_some() {
                w += 6.0;
            }
            w += ctx.fonts_mut(|f| f.layout_no_wrap(self.label.to_owned(), self.font(), Color32::WHITE).size().x);
        }
        let w = w.ceil();
        self.max_w.map_or(w, |m| w.min(m))
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(self.measure(ui), self.height());
        let (rect, resp) = ui.allocate_exact_size(size, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint_at(ui, rect, &resp);
        resp
    }

    pub fn show_at(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = self.id_salt.unwrap_or_else(|| ui.next_auto_id());
        let resp = ui.interact(rect, id, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint_at(ui, rect, &resp);
        resp
    }

    fn paint_at(&self, ui: &Ui, rect: Rect, resp: &Response) {
        if !self.label.is_empty() {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, self.label));
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        let k = t();
        let h = anim(ui, resp.id.with("h"), resp.hovered() && self.enabled, T_FAST);
        let down = resp.is_pointer_button_down_on() && self.enabled;
        let d = anim(ui, resp.id.with("d"), down, T_INSTANT);
        let mut p = ui.painter().clone();
        if !self.enabled {
            p.multiply_opacity(k.disabled_opacity);
        }
        // :active → translateY(.5px) scale(.985)
        let rect = if d > 0.0 {
            let s = 1.0 - 0.015 * d;
            Rect::from_center_size(rect.center() + vec2(0.0, 0.5 * d), rect.size() * s)
        } else {
            rect
        };
        let r = 8.0;
        let (bg, bg_h, fg) = match self.kind {
            Kind::Normal => (k.control_bg, k.control_bg_hover, k.text_primary),
            Kind::Danger => (k.control_bg, k.control_bg_hover, k.danger),
            Kind::Primary => (k.accent_solid, k.accent_solid_hover, k.accent_contrast),
            Kind::Ghost => (Color32::TRANSPARENT, k.state_hover, k.text_primary),
            Kind::DangerSolid => (with_alpha(k.danger, 0.92), k.danger, Color32::WHITE),
            Kind::Done => (with_alpha(k.success, 0.12), with_alpha(k.success, 0.20), k.success),
            Kind::Tint(c) => {
                let (fg, _, _) = pill_colors(c);
                (with_alpha(c, if dark() { 0.30 } else { 0.16 }), with_alpha(c, if dark() { 0.40 } else { 0.24 }), fg)
            }
        };
        let fg = self.fg.unwrap_or(if self.neu && self.kind == Kind::Ghost { k.text_secondary } else { fg });
        let mut bgc = theme::lerp(bg, bg_h, h);
        if d > 0.0 && matches!(self.kind, Kind::Normal | Kind::Danger) {
            bgc = theme::lerp(bgc, k.control_bg_pressed, d);
        }
        if self.neu {
            // Raised until pressed (or picked), then sunk into the row.
            let sel = anim(ui, resp.id.with("sel"), matches!(self.kind, Kind::Tint(_)), T_BASE);
            let press = sel.max(d);
            let (base, ..) = paint::neu_colors();
            paint::neu_lift(&p, rect, r, 2.0 + h, 4.0 + 1.5 * h, 1.0 - press);
            fill(&p, rect, r, base);
            if let Kind::Tint(c) = self.kind {
                fill(&p, rect, r, with_alpha(c, if dark() { 0.18 } else { 0.11 } * sel));
            }
            paint::neu_hollow(&p, rect, r, 4.0, press);
        } else {
        match self.kind {
            Kind::Primary => {
                paint::shadow(&p, rect, r, 4.0, 14.0, -4.0, k.accent_a(0.55));
                paint::shadow(&p, rect, r, 1.0, 2.0, 0.0, rgba(0, 0, 0, 0.25));
                fill(&p, rect, r, bgc);
                ring(&p, rect, r, 1.0, rgba(255, 255, 255, 0.06));
                top_line(&p, rect, r, rgba(255, 255, 255, 0.22));
            }
            Kind::Ghost => fill(&p, rect, r, bgc),
            Kind::DangerSolid => {
                fill(&p, rect, r, bgc);
                top_line(&p, rect, r, rgba(255, 255, 255, 0.18));
            }
            Kind::Done => {
                fill(&p, rect, r, bgc);
                ring(&p, rect, r, 1.0, with_alpha(k.success, 0.22));
            }
            Kind::Tint(c) => {
                // Lighter at the top, deeper at the bottom.
                let (top, h) = (rect.top(), rect.height().max(1.0));
                let deep = theme::lerp(bgc, with_alpha(c, if dark() { 0.46 } else { 0.30 }), 0.6);
                paint::rounded_mesh(&p, rect, r, &|q| theme::lerp(bgc, deep, ((q.y - top) / h).clamp(0.0, 1.0)));
                ring(&p, rect, r, 1.0, with_alpha(c, if dark() { 0.50 } else { 0.34 }));
            }
            Kind::Normal | Kind::Danger => {
                fill(&p, rect, r, bgc);
                ring(&p, rect, r, 1.0, k.control_border);
                top_line(&p, rect, r, k.highlight_top);
            }
        }
        }
        focus_ring(&p, resp, rect, r);
        // Content, centred.
        let g = (!self.label.is_empty()).then(|| text(ui, self.label, self.font(), fg));
        let isz = self.icon.map(|(_, s)| s).unwrap_or(0.0);
        let gap = if g.is_some() && self.icon.is_some() { 6.0 - 2.0 } else { 0.0 };
        let content = isz + gap + g.as_ref().map_or(0.0, |g| g.size().x);
        let mut x = rect.center().x - content / 2.0;
        if let Some((i, s)) = self.icon {
            icon(&p, pos2(x + s / 2.0, rect.center().y), s, i, fg);
            x += s + gap;
        }
        if let Some(g) = g {
            let avail = rect.right() - x - 4.0;
            if g.size().x > avail + 0.5 {
                let g2 = trunc(ui, self.label, self.font(), fg, avail);
                put_left(&p, &g2, x, rect.center().y, fg);
            } else {
                put_left(&p, &g, x, rect.center().y, fg);
            }
        }
    }
}

/// `.tb-btn`: a borderless square icon button (label goes in a tooltip).
pub struct TbBtn {
    icon: Icon,
    size: Vec2,
    icon_size: f32,
    radius: f32,
    color: Option<Color32>,
    danger: bool,
    enabled: bool,
    angle: f32,
}

impl TbBtn {
    pub fn new(i: Icon) -> Self {
        TbBtn { icon: i, size: vec2(34.0, 34.0), icon_size: 16.0, radius: 9.0, color: None, danger: false, enabled: true, angle: 0.0 }
    }
    /// Turns the icon (radians).
    pub fn angle(mut self, a: f32) -> Self {
        self.angle = a;
        self
    }
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = vec2(w, h);
        self
    }
    pub fn icon_size(mut self, s: f32) -> Self {
        self.icon_size = s;
        self
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn show_at(self, ui: &mut Ui, rect: Rect, id: Id) -> Response {
        let resp = ui.interact(rect, id, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint(ui, rect, &resp, 1.0);
        resp
    }

    /// Same, faded by `opacity` (hover-revealed tools).
    pub fn show_faded(self, ui: &mut Ui, rect: Rect, id: Id, opacity: f32) -> Response {
        let resp = ui.interact(rect, id, if self.enabled && opacity > 0.01 { Sense::click() } else { Sense::hover() });
        self.paint(ui, rect, &resp, opacity);
        resp
    }

    fn paint(&self, ui: &Ui, rect: Rect, resp: &Response, opacity: f32) {
        if opacity <= 0.0 || !ui.is_rect_visible(rect) {
            return;
        }
        let k = t();
        let h = anim(ui, resp.id.with("h"), resp.hovered() && self.enabled, T_FAST);
        let down = resp.is_pointer_button_down_on() && self.enabled;
        let mut p = ui.painter().clone();
        p.multiply_opacity(opacity * if self.enabled { 1.0 } else { 0.35 });
        let base = self.color.unwrap_or(k.text_secondary);
        let (bg, fg) = if self.danger {
            (with_alpha(k.danger, 0.10 * h), theme::lerp(base, k.danger, h))
        } else {
            (fade(k.state_hover, h), theme::lerp(base, k.text_primary, h))
        };
        let bg = if down && !self.danger { k.state_pressed } else { bg };
        fill(&p, rect, self.radius, bg);
        super::icons::paint_rotated(&p, rect.center(), self.icon_size, self.icon, fg, self.angle);
        focus_ring(&p, resp, rect, self.radius);
    }
}

/// `:focus-visible` → `--focus-ring`: a 2 px surface-coloured gap, then 2 px of accent
/// at 75 %. In egui only keyboard navigation focuses these widgets, never a click.
pub fn focus_ring(p: &Painter, resp: &Response, rect: Rect, radius: f32) {
    if !resp.has_focus() {
        return;
    }
    let k = t();
    let base = if dark() { Color32::from_rgb(0x0d, 0x0e, 0x13) } else { Color32::from_rgb(0xfb, 0xfb, 0xfd) };
    // `ring` strokes inside its rect: 0–2 px out is the gap, 2–4 px the accent.
    ring(p, rect.expand(2.0), radius + 2.0, 2.0, base);
    ring(p, rect.expand(4.0), radius + 4.0, 2.0, k.accent_a(0.75));
}

// ── Inputs ──────────────────────────────────────────────────────────────────

pub struct InputOut {
    pub resp: Response,
    pub changed: bool,
    pub enter: bool,
}

/// Paints the `.input` box (or `.textarea`) state: focus ring or invalid ring.
pub(super) fn input_box(p: &Painter, rect: Rect, focused: f32, invalid: bool) {
    let k = t();
    let r = 8.0;
    fill(p, rect, r, k.input_bg);
    // inset 0 1px 2px rgb(0 0 0 / .12): a soft line just inside the top.
    p.hline((rect.left() + 4.0)..=(rect.right() - 4.0), rect.top() + 1.0, Stroke::new(1.0, rgba(0, 0, 0, 0.05)));
    if invalid {
        halo(p, rect, r, 3.0, with_alpha(k.danger, 0.18));
        ring(p, rect, r, 1.0, k.danger);
    } else {
        if focused > 0.0 {
            halo(p, rect, r, 3.0, k.accent_a(0.22 * focused));
        }
        ring(p, rect, r, 1.0, theme::lerp(k.input_border, k.accent, focused));
    }
}

/// A search well pressed into the surface; focus deepens it and adds a soft accent rim.
pub(super) fn neu_input_box(p: &Painter, rect: Rect, focused: f32) {
    let k = t();
    let r = rect.height() / 2.0;
    let (base, ..) = paint::neu_colors();
    fill(p, rect, r, base);
    paint::neu_hollow(p, rect, r, 5.0 + 2.0 * focused, 1.0);
    if focused > 0.0 {
        ring(p, rect, r, 1.0, k.accent_a(0.45 * focused));
    }
}

pub struct Input<'a> {
    pub id: Id,
    /// The neumorphic well (page search boxes).
    pub neu: bool,
    pub value: &'a mut String,
    pub placeholder: &'a str,
    pub icon: Option<Icon>,
    pub invalid: bool,
    pub password: bool,
    pub mono: bool,
    /// Room kept free at the box's right end for buttons drawn inside it.
    pub trail: f32,
}

impl<'a> Input<'a> {
    pub fn new(id: Id, value: &'a mut String) -> Self {
        Input { id, neu: false, value, placeholder: "", icon: None, invalid: false, password: false, mono: false, trail: 0.0 }
    }
    pub fn neu(mut self) -> Self {
        self.neu = true;
        self
    }
    pub fn trail(mut self, w: f32) -> Self {
        self.trail = w;
        self
    }
    pub fn placeholder(mut self, p: &'a str) -> Self {
        self.placeholder = p;
        self
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn invalid(mut self, b: bool) -> Self {
        self.invalid = b;
        self
    }
    pub fn password(mut self, b: bool) -> Self {
        self.password = b;
        self
    }

    /// A 30 px tall single-line field filling `rect`'s width.
    pub fn show_at(self, ui: &mut Ui, rect: Rect) -> InputOut {
        let k = t();
        let had_focus = ui.memory(|m| m.has_focus(self.id));
        // Enter is ours (submit), not the field's (which would drop focus).
        let enter = had_focus && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.any());
        let focus_t = anim(ui, self.id.with("f"), had_focus, T_FAST);
        if self.neu {
            neu_input_box(ui.painter(), rect, focus_t);
        } else {
            input_box(ui.painter(), rect, focus_t, self.invalid);
        }
        let mut x = rect.left() + if self.neu { 12.0 } else { 10.0 };
        if let Some(i) = self.icon {
            icon(ui.painter(), pos2(x + 7.0, rect.center().y), 14.0, i, k.text_tertiary);
            x += 14.0 + 8.0;
        }
        let inner = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - 10.0 - self.trail, rect.bottom()));
        let f = if self.mono { theme::mono(size::BASE) } else { font(size::BASE, 400) };
        let hint = egui::RichText::new(self.placeholder).color(k.text_tertiary).font(f.clone());
        let out = TextEdit::singleline(self.value)
            .id(self.id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(f)
            .text_color(k.text_primary)
            .hint_text(hint)
            .password(self.password)
            .desired_width(inner.width())
            .align(egui::Align2::LEFT_CENTER)
            .min_size(vec2(inner.width(), inner.height()))
            .return_key(None::<KeyboardShortcut>)
            .show(&mut ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center))));
        let resp: Response = out.response.response.clone();
        // Clicking the padding focuses the field too, like a <label>.
        let frame = ui.interact(rect, self.id.with("box"), Sense::click());
        if frame.clicked() {
            ui.memory_mut(|m| m.request_focus(self.id));
        }
        InputOut { changed: resp.changed(), resp, enter }
    }
}

/// `.textarea`: multi-line, Enter submits, Shift+Enter adds a line.
pub struct TextArea<'a> {
    pub id: Id,
    pub value: &'a mut String,
    pub rows: usize,
    pub invalid: bool,
}

pub const LINE: f32 = 19.5; // 13 px × line-height 1.5

impl<'a> TextArea<'a> {
    pub fn height(rows: usize) -> f32 {
        (rows as f32 * LINE + 16.0).max(72.0)
    }

    pub fn show(self, ui: &mut Ui, width: f32) -> InputOut {
        let k = t();
        let h = Self::height(self.rows);
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let had_focus = ui.memory(|m| m.has_focus(self.id));
        let enter = had_focus && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt);
        if enter {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let focus_t = anim(ui, self.id.with("f"), had_focus, T_FAST);
        input_box(ui.painter(), rect, focus_t, self.invalid);
        let inner = rect.shrink2(vec2(10.0, 8.0));
        let mut layouter = |ui: &Ui, s: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = LayoutJob::default();
            let mut f = egui::TextFormat::simple(font(size::BASE, 400), t().text_primary);
            f.line_height = Some(LINE);
            job.append(s.as_str(), 0.0, f);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|fo| fo.layout_job(job))
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        let out = egui::ScrollArea::vertical()
            .id_salt(self.id.with("scroll"))
            .max_height(inner.height())
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                TextEdit::multiline(self.value)
                    .id(self.id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .text_color(k.text_primary)
                    .desired_width(inner.width())
                    .min_size(vec2(inner.width(), inner.height()))
                    .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    .lock_focus(false)
                    .layouter(&mut layouter)
                    .show(ui)
            })
            .inner;
        let resp: Response = out.response.response.clone();
        let frame = ui.interact(rect, self.id.with("box"), Sense::click());
        if frame.clicked() {
            ui.memory_mut(|m| m.request_focus(self.id));
        }
        InputOut { changed: resp.changed(), resp, enter }
    }
}

/// Puts the text cursor at the end (or selects all) of a TextEdit.
pub fn set_cursor(ui: &Ui, id: Id, len_chars: usize, select_all: bool) {
    use egui::text::{CCursor, CCursorRange};
    if let Some(mut st) = TextEdit::load_state(ui.ctx(), id) {
        let r = if select_all { CCursorRange::two(CCursor::new(0), CCursor::new(len_chars)) } else { CCursorRange::one(CCursor::new(len_chars)) };
        st.cursor.set_char_range(Some(r));
        st.store(ui.ctx(), id);
    } else {
        let mut st = egui::text_edit::TextEditState::default();
        let r = if select_all { CCursorRange::two(CCursor::new(0), CCursor::new(len_chars)) } else { CCursorRange::one(CCursor::new(len_chars)) };
        st.cursor.set_char_range(Some(r));
        st.store(ui.ctx(), id);
    }
}

// ── Toggles ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    Mixed,
}

/// `.checkbox`, 16 px, painted centred in `cell` and faded by `opacity`.
pub fn checkbox(ui: &mut Ui, cell: Rect, id: Id, state: Check, opacity: f32) -> Response {
    let k = t();
    let rect = Rect::from_center_size(cell.center(), vec2(16.0, 16.0));
    let resp = ui.interact(rect.expand(3.0), id, if opacity > 0.01 { Sense::click() } else { Sense::hover() });
    // `.checkbox:focus-visible` shows it even when the row would hide it.
    let opacity = if resp.has_focus() { 1.0 } else { opacity };
    if opacity <= 0.0 || !ui.is_rect_visible(rect) {
        return resp;
    }
    let mut p = ui.painter().clone();
    p.multiply_opacity(opacity);
    focus_ring(&p, &resp, rect, 5.0);
    let on = state != Check::Off;
    // check-pop: scale 1 → 1.14 → 1 over 300 ms when it turns on.
    let a = ui.ctx().animate_bool_with_time(id.with("pop"), on, 0.3);
    let s = if on && a < 1.0 { 1.0 + 0.14 * (std::f32::consts::PI * a).sin() } else { 1.0 };
    let rect = Rect::from_center_size(rect.center(), rect.size() * s);
    if on {
        fill(&p, rect, 5.0, k.accent_solid);
        top_line(&p, rect, 5.0, rgba(255, 255, 255, 0.2));
        icon(&p, rect.center(), 12.0, if state == Check::On { Icon::Check } else { Icon::Plus }, k.accent_contrast);
    } else {
        fill(&p, rect, 5.0, k.input_bg);
        ring(&p, rect, 5.0, 1.5, k.border_strong);
    }
    resp
}

/// `.switch-row`: switch + label, as one button.
pub fn switch_row(ui: &mut Ui, id: Id, on: bool, label: &str, enabled: bool) -> Response {
    let k = t();
    let g = text(ui, label, font(size::SM, 400), k.text_secondary);
    let size = vec2(32.0 + 8.0 + g.size().x, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let mut p = ui.painter().clone();
    if !enabled {
        p.multiply_opacity(k.disabled_opacity);
    }
    let h = anim(ui, id.with("h"), resp.hovered() && enabled, T_FAST);
    let tr = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), vec2(32.0, 18.0));
    let x = ui.ctx().animate_bool_with_time_and_easing(id.with("s"), on, T_BASE, ease_spring);
    fill(&p, tr, 9.0, theme::lerp(k.switch_off, k.accent_solid, x.clamp(0.0, 1.0)));
    ring(&p, tr, 9.0, 1.0, k.border_subtle);
    let knob = pos2(tr.left() + 2.0 + 7.0 + 14.0 * x, tr.center().y);
    p.circle_filled(knob + vec2(0.0, 1.0), 7.5, rgba(0, 0, 0, 0.15));
    p.circle_filled(knob, 7.0, Color32::WHITE);
    p.circle_stroke(knob, 7.0, Stroke::new(0.5, rgba(0, 0, 0, 0.06)));
    let c = theme::lerp(k.text_secondary, k.text_primary, h);
    put_left(&p, &g, tr.right() + 8.0, rect.center().y, c);
    focus_ring(&p, &resp, tr, 9.0);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, label));
    resp
}

// ── Segmented tabs ──────────────────────────────────────────────────────────

pub fn segmented(ui: &mut Ui, id: Id, items: &[(&str, usize)], selected: &mut usize) -> Response {
    let k = t();
    let lf = font(size::SM, 500);
    let cf = num(size::XS, 400);
    let widths: Vec<(Arc<Galley>, Arc<Galley>, f32)> = items
        .iter()
        .map(|(l, c)| {
            let gl = text(ui, l, lf.clone(), k.text_primary);
            let gc = text(ui, &c.to_string(), cf.clone(), k.text_tertiary);
            let w = 10.0 + gl.size().x + 6.0 + gc.size().x + 10.0;
            (gl, gc, w.ceil())
        })
        .collect();
    let total = 4.0 + widths.iter().map(|w| w.2).sum::<f32>() + 2.0 * (items.len().saturating_sub(1)) as f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(total, 30.0), Sense::hover());
    let p = ui.painter().clone();
    fill(&p, rect, 8.0, k.control_bg);
    ring(&p, rect, 8.0, 1.0, k.control_border);
    let mut rects = Vec::with_capacity(items.len());
    let mut x = rect.left() + 2.0;
    for (_, _, w) in &widths {
        rects.push(Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(*w, 26.0)));
        x += w + 2.0;
    }
    // Clicks first, so the pill sets off in the same frame.
    let resps: Vec<Response> = rects.iter().enumerate().map(|(i, r)| ui.interact(*r, id.with(i), Sense::click())).collect();
    if let Some(i) = resps.iter().position(|r| r.clicked()) {
        *selected = i;
    }
    if let Some(target) = rects.get(*selected) {
        tab_pill(ui, &p, id, rect.left(), *target);
    }
    for (i, ((gl, gc, _), r)) in widths.iter().zip(&rects).enumerate() {
        let ir = &resps[i];
        ir.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, *selected == i, items[i].0));
        let h = anim(ui, ir.id.with("h"), ir.hovered(), T_FAST);
        let s = anim(ui, ir.id.with("s"), *selected == i, T_BASE);
        let c = theme::lerp(k.text_secondary, k.text_primary, h.max(s));
        put_left(&p, gl, r.left() + 10.0, r.center().y, c);
        put_left(&p, gc, r.left() + 10.0 + gl.size().x + 6.0, r.center().y, k.text_tertiary);
        focus_ring(&p, ir, *r, 6.0);
    }
    resp
}

/// How long a tab pill takes to slide to a newly picked tab.
pub const TAB_SLIDE: f32 = 0.32;

#[derive(Clone, Copy)]
struct Slide {
    /// Pill (left, width) relative to the control, where it set off from and where it goes.
    from: (f32, f32),
    to: (f32, f32),
    /// 0..1 progress, advanced once per frame by that frame's time (at most 1/30 s), so a slow
    /// frame (a new page's first one) can't swallow the slide.
    p: f32,
    frame: u64,
}

/// The selected-tab pill of every segmented control: it slides (with a soft spring) from where
/// it is to `target`, even when the pick changes mid-slide. `origin_x` is the control's left
/// edge; the slide is kept relative to it, so a control that moves doesn't animate.
pub fn tab_pill(ui: &Ui, p: &Painter, id: Id, origin_x: f32, target: Rect) {
    tab_pill_styled(ui, p, id, origin_x, target, false);
}

fn tab_pill_styled(ui: &Ui, p: &Painter, id: Id, origin_x: f32, target: Rect, neu: bool) {
    let key = id.with("pill");
    let frame = ui.ctx().cumulative_frame_nr();
    let to = (target.left() - origin_x, target.width());
    let dur = if reduce_motion() { 0.0 } else { TAB_SLIDE };
    let mut s = ui.data(|d| d.get_temp::<Slide>(key)).unwrap_or(Slide { from: to, to, p: 1.0, frame });
    // Not drawn last frame (its page or row was away): it shows where it belongs, no slide
    // from wherever it was left.
    if frame > s.frame + 1 {
        s = Slide { from: to, to, p: 1.0, frame };
    }
    if s.frame != frame {
        let dt = ui.input(|i| i.unstable_dt).clamp(0.0, 1.0 / 30.0);
        s.p = if dur <= 0.0 { 1.0 } else { (s.p + dt / dur).min(1.0) };
        s.frame = frame;
    }
    let at = |s: &Slide| {
        let e = ease_spring(s.p);
        (s.from.0 + (s.to.0 - s.from.0) * e, s.from.1 + (s.to.1 - s.from.1) * e)
    };
    if (to.0 - s.to.0).abs() > 0.5 || (to.1 - s.to.1).abs() > 0.5 {
        s = Slide { from: at(&s), to, p: if dur <= 0.0 { 1.0 } else { 0.0 }, frame };
    }
    if s.p < 1.0 {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(key, s));
    let (l, w) = at(&s);
    let r = Rect::from_min_size(pos2(origin_x + l, target.top()), vec2(w.max(8.0), target.height()));
    if neu {
        // A small raised key sitting in the groove.
        paint::neu_key(p, r, 7.0);
        return;
    }
    if dark() {
        paint::shadow(p, r, 6.0, 1.0, 2.0, 0.0, rgba(0, 0, 0, 0.25));
        fill(p, r, 6.0, t().surface_overlay);
        ring(p, r, 6.0, 1.0, t().border_subtle);
        top_line(p, r, 6.0, rgba(255, 255, 255, 0.06));
    } else {
        paint::shadow(p, r, 6.0, 1.0, 2.0, 0.0, rgba(16, 20, 40, 0.12));
        fill(p, r, 6.0, Color32::WHITE);
        halo(p, r, 6.0, 1.0, rgba(16, 20, 40, 0.05));
    }
}

/// The same segmented look, absolutely placed, labels only (the page switch).
/// Returns the clicked index and the control's rect. `keys`: a shortcut shown in each item's
/// tooltip (empty for none).
pub fn tabs_tips(ui: &mut Ui, id: Id, x: f32, cy: f32, items: &[&str], selected: usize, keys: &[&'static str]) -> (Option<usize>, Rect) {
    tabs_styled(ui, id, x, cy, items, selected, keys, false)
}

/// The page switch in the neumorphic style: a groove pressed into the surface with the picked
/// tab as a raised key gliding along it.
pub fn tabs_neu(ui: &mut Ui, id: Id, x: f32, cy: f32, items: &[&str], selected: usize, keys: &[&'static str]) -> (Option<usize>, Rect) {
    tabs_styled(ui, id, x, cy, items, selected, keys, true)
}

#[allow(clippy::too_many_arguments)]
fn tabs_styled(ui: &mut Ui, id: Id, x: f32, cy: f32, items: &[&str], selected: usize, keys: &[&'static str], neu: bool) -> (Option<usize>, Rect) {
    let k = t();
    let lf = font(size::SM, 500);
    let gs: Vec<Arc<Galley>> = items.iter().map(|l| text(ui, l, lf.clone(), k.text_primary)).collect();
    let pad = if neu { 14.0 } else { 12.0 };
    let (inset, gap, h) = if neu { (4.0, 4.0, 34.0) } else { (2.0, 2.0, 30.0) };
    let widths: Vec<f32> = gs.iter().map(|g| (pad + g.size().x + pad).ceil()).collect();
    let total = 2.0 * inset + widths.iter().sum::<f32>() + gap * (items.len().saturating_sub(1)) as f32;
    // Whole pixels, or the soft edges smear unevenly and the bar looks off-centre.
    let x = x.round();
    let rect = Rect::from_min_size(pos2(x, (cy - h / 2.0).round()), vec2(total, h));
    // Tabs shown or hidden (Settings): the bar is laid out afresh, so the pill takes its new
    // place at once instead of gliding across a bar that has already changed under it.
    let sig = items.join("\u{1}");
    let sig_id = id.with("items");
    if ui.data(|d| d.get_temp::<String>(sig_id)).is_some_and(|old| old != sig) {
        ui.data_mut(|d| d.remove::<Slide>(id.with("pill")));
    }
    ui.data_mut(|d| d.insert_temp(sig_id, sig));
    let p = ui.painter().clone();
    if neu {
        // The groove lets the colour field through, so it reads as cut into it.
        let (base, ..) = paint::neu_colors();
        fill(&p, rect, 11.0, fade(base, 0.55));
        paint::neu_hollow_even(&p, rect, 11.0, 4.0, 0.9);
        // An even light rim outside, so the groove's edge weighs the same all round.
        halo(&p, rect, 11.0, 1.0, theme::fade(paint::neu_colors().1, 0.6));
    } else {
        fill(&p, rect, 8.0, k.control_bg);
        ring(&p, rect, 8.0, 1.0, k.control_border);
    }
    let mut rects = Vec::with_capacity(items.len());
    let mut cx = rect.left() + inset;
    for w in &widths {
        rects.push(Rect::from_min_size(pos2(cx, rect.top() + inset), vec2(*w, h - 2.0 * inset)));
        cx += w + gap;
    }
    // Clicks first, so the pill sets off in the same frame as the click. Each tab is known by
    // its label, so its hover and selected shading stay with it when tabs come and go.
    let resps: Vec<Response> = rects.iter().enumerate().map(|(i, r)| ui.interact(*r, id.with(items[i]), Sense::click())).collect();
    let clicked = resps.iter().position(|r| r.clicked());
    let shown = clicked.unwrap_or(selected);
    if let Some(target) = rects.get(shown) {
        tab_pill_styled(ui, &p, id, x, *target, neu);
    }
    for (i, (g, r)) in gs.iter().zip(&rects).enumerate() {
        let ir = &resps[i];
        ir.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected == i, items[i]));
        if let Some(&key) = keys.get(i).filter(|k| !k.is_empty()) {
            tip(ir, items[i], Some(key));
        }
        let h = anim(ui, ir.id.with("h"), ir.hovered(), T_FAST);
        let s = anim(ui, ir.id.with("s"), shown == i, T_BASE);
        let c = if neu { theme::lerp(theme::lerp(k.text_tertiary, k.text_primary, h), k.accent, s) } else { theme::lerp(k.text_secondary, k.text_primary, h.max(s)) };
        if neu {
            // Capitals sit 1 px above the box's centre: its optical centre, not its geometric one.
            let g = text(ui, items[i], lf.clone(), c);
            put_center(&p, &g, r.center() - vec2(0.0, 1.0), c);
        } else {
            put_center(&p, g, r.center(), c);
        }
        focus_ring(&p, ir, *r, 6.0);
    }
    (clicked, rect)
}

/// The OS "Show animations in Windows" setting is off (checked every few seconds).
pub fn reduce_motion() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CACHE: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let c = CACHE.load(Ordering::Relaxed);
    if c != 0 && now.saturating_sub(c >> 1) < 5 {
        return c & 1 == 1;
    }
    #[cfg(windows)]
    let off = {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into `on`.
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0) };
        on == 0
    };
    #[cfg(not(windows))]
    let off = false;
    CACHE.store((now << 1) | off as u64, Ordering::Relaxed);
    off
}

/// A skeleton block with a soft light band sweeping across it (2 s period, 15 fps).
pub fn shimmer(ui: &Ui, rect: Rect, r: f32) {
    let k = t();
    let p = ui.painter();
    fill(p, rect, r, k.ink(0.06));
    if reduce_motion() {
        return;
    }
    let now = ui.input(|i| i.time);
    let span = ui.clip_rect().width().max(1.0) + 240.0;
    let x = ui.clip_rect().left() - 240.0 + ((now % 2.0) / 2.0) as f32 * span;
    let band = Rect::from_min_max(pos2(x.max(rect.left()), rect.top()), pos2((x + 240.0).min(rect.right()), rect.bottom()));
    if band.width() > 0.0 {
        let mid = x + 120.0;
        super::paint::rounded_mesh(p, band, r.min(band.width() / 2.0), &|q| {
            let d = 1.0 - ((q.x - mid).abs() / 120.0).min(1.0);
            k.ink(0.05 * d * d)
        });
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
}

// ── Badges, key caps, shop pills ────────────────────────────────────────────

/// Colours of a `.shop-pill` for a shop colour: (text, background, ring).
pub fn pill_colors(shop: Color32) -> (Color32, Color32, Color32) {
    if dark() {
        (theme::mix(shop, 0.45, Color32::WHITE), with_alpha(shop, 0.26), with_alpha(shop, 0.40))
    } else {
        (shop, with_alpha(shop, 0.12), with_alpha(shop, 0.22))
    }
}

pub fn pill_width(ui: &Ui, name: &str) -> f32 {
    (text(ui, name, font(size::SM, 600), Color32::WHITE).size().x + 16.0).ceil()
}

/// Paints a `.shop-pill` into `rect` (22 px tall), text centred and cut to fit.
pub fn shop_pill_at(ui: &Ui, p: &Painter, rect: Rect, name: &str, color: Color32) {
    let (fg, bg, rg) = pill_colors(color);
    fill(p, rect, 6.0, bg);
    ring(p, rect, 6.0, 1.0, rg);
    let g = trunc(ui, name, font(size::SM, 600), fg, rect.width() - 16.0);
    put_center(p, &g, rect.center(), fg);
}

/// The neumorphic shop badge: a convex pill in the shop's colour, text centred and cut to fit.
pub fn shop_pill_neu(ui: &Ui, p: &Painter, rect: Rect, name: &str, color: Color32) {
    let (fg, ..) = pill_colors(color);
    let (face, deep) = if dark() { (with_alpha(color, 0.22), with_alpha(color, 0.36)) } else { (with_alpha(color, 0.10), with_alpha(color, 0.24)) };
    paint::neu_convex(p, rect, rect.height() / 2.0, face, deep);
    let g = trunc(ui, name, font(size::SM, 600), fg, rect.width() - 16.0);
    put_center(p, &g, rect.center(), fg);
}

/// The neumorphic row card: raised and soft, lifting a little more under the pointer, sunk
/// into the panel while picked. `lift` 0..1 (flatter for finished rows), `hover` and `sunk` 0..1.
pub fn neu_row(p: &Painter, rect: Rect, lift: f32, hover: f32, sunk: f32) {
    let r = 12.0;
    let (base, ..) = paint::neu_colors();
    paint::neu_lift(p, rect, r, 4.0 + 1.5 * hover, 9.0 + 3.0 * hover, lift * (1.0 - sunk));
    fill(p, rect, r, base);
    paint::neu_hollow(p, rect, r, 6.0, sunk);
}

/// The colour for a shop's hex string; unknown → tertiary text.
pub fn shop_color(s: &str) -> Color32 {
    hex(s).unwrap_or(t().text_tertiary)
}

// ── Menu rows (popovers) ────────────────────────────────────────────────────

/// A 28 px `.menu__item`; `active` = keyboard/hover highlight.
pub fn menu_row(ui: &mut Ui, id: Id, width: f32, active: bool) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let a = anim(ui, id.with("h"), active || resp.hovered(), T_FAST);
    fill(ui.painter(), rect, 6.0, fade(t().menu_hover, a));
    (rect, resp)
}

/// `.dot`: 9 px colour dot.
pub fn dot(p: &Painter, center: Pos2, c: Color32) {
    p.circle_filled(center, 4.5, c);
}

pub fn galley_w_ctx(ctx: &egui::Context, s: &str, f: FontId) -> f32 {
    ctx.fonts_mut(|x| x.layout_no_wrap(s.to_owned(), f, Color32::WHITE).size().x)
}

pub fn galley_w(ui: &Ui, s: &str, f: FontId) -> f32 {
    text(ui, s, f, Color32::WHITE).size().x
}

/// A plain horizontal divider line.
pub fn divider(p: &Painter, x0: f32, x1: f32, y: f32) {
    p.hline(x0..=x1, y + 0.5, Stroke::new(1.0, t().divider));
}

/// Focuses `id` once `flag` is set, but not on a frame where a click is finishing:
/// egui drops a text field's focus when a click lands outside it, so a request made
/// by that same click would be lost. Returns true on the frame focus was requested.
pub fn take_focus(ui: &Ui, flag: &mut bool, id: Id) -> bool {
    if !*flag {
        return false;
    }
    // Nor on a dialog's first frame: egui lays a new window out once invisibly and throws
    // that pass away, and a field there can't take focus.
    if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) || !ui.is_visible() || ui.is_sizing_pass() || ui.ctx().will_discard() {
        ui.ctx().request_repaint();
        return false;
    }
    *flag = false;
    ui.memory_mut(|m| m.request_focus(id));
    true
}
