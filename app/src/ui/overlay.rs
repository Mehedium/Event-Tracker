//! Floating layers: modal dialogs (scrim + glass card), popovers, toasts and the tooltip.
//! Matches hosts.tsx: the same sizes, motion and dismissal rules.

use egui::emath::TSTransform;
use egui::{pos2, vec2, Align, Align2, Area, Color32, Context, Id, LayerId, Layout, Margin, Order, Rect, Sense, Shape, Ui};

use super::icons::Icon;
use super::paint::{self, Glass};
use super::theme::{dark, font, rgba, size, t};
use super::widgets::{self as w, ease_out, Btn, Kind, TbBtn};

/// Where an opening/closing layer is in its animation.
#[derive(Clone, Copy)]
pub struct Phase {
    /// 0 → 1 while opening; 1 → 0 while closing.
    pub t: f32,
    pub closing: bool,
    /// Salts the layer id. egui keeps layers that all ask to be on top in the order they were
    /// first made, so a layer id reused from earlier (the confirm) would stay under a dialog
    /// opened after it. A new id per opening always lands on top.
    pub layer: u64,
}

pub struct ModalOut {
    /// Scrim click or the × button.
    pub close: bool,
}

pub struct ModalSpec<'a> {
    pub id: Id,
    pub width: f32,
    pub phase: Phase,
    /// `.modal--confirm`: no body, taller header.
    pub confirm: bool,
    /// Fixed body height (History).
    pub body_height: Option<f32>,
    /// Drawn before the title (Shop manager, History).
    pub icon: Option<Icon>,
    pub title: &'a str,
}

/// A modal dialog. `title_extra` paints next to the title (the entry dialog's shop switch).
pub fn modal<R>(
    ctx: &Context,
    spec: ModalSpec<'_>,
    title_extra: Option<&mut dyn FnMut(&mut Ui)>,
    body: impl FnOnce(&mut Ui) -> R,
    footer: Option<&mut dyn FnMut(&mut Ui)>,
) -> ModalOut {
    let screen = ctx.content_rect();
    let k = t();
    let Phase { t: raw, closing, layer } = spec.phase;
    let e = ease_out(raw);
    let mut close = false;
    let area_id = spec.id.with(("layer", layer));

    // Scrim: fades over 160 ms; a press on it closes the dialog.
    let scrim_id = area_id.with("scrim");
    let scrim_a = (raw * 0.22 / 0.16).min(1.0);
    let scrim = Area::new(scrim_id).order(Order::Foreground).fixed_pos(screen.min).interactable(!closing).constrain(false).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, theme_fade(k.scrim, scrim_a));
        r
    });
    if !closing && scrim.inner.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed()) {
        close = true;
    }
    ctx.move_to_top(scrim.response.layer_id);

    let max_h = screen.height() - 48.0;
    let width = spec.width.min(screen.width() - 48.0);
    let area = Area::new(area_id)
        .order(Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(screen.center())
        .interactable(!closing)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            ui.multiply_opacity(e);
            let painter = ui.painter().clone();
            let bg = painter.add(Shape::Noop);
            let top = ui.cursor().top();
            let left = ui.max_rect().left();

            // Header: 14 12 10 20 (confirm: bottom 16), title 16/600, close 30×30.
            let hb = if spec.confirm { 16.0 } else { 10.0 };
            let (hr, _) = ui.allocate_exact_size(vec2(width, 14.0 + 30.0 + hb), Sense::hover());
            let row = Rect::from_min_max(pos2(hr.left() + 20.0, hr.top() + 14.0), pos2(hr.right() - 12.0, hr.top() + 44.0));
            let close_r = Rect::from_min_size(pos2(row.right() - 30.0, row.top()), vec2(30.0, 30.0));
            let cr = TbBtn::new(Icon::X).size(30.0, 30.0).icon_size(16.0).show_at(ui, close_r, spec.id.with("close"));
            w::tip(&cr, "Close", Some("Esc"));
            if cr.clicked() {
                close = true;
            }
            let tx = if let Some(i) = spec.icon {
                w::icon(&painter, pos2(row.left() + 9.0, row.center().y), 18.0, i, k.text_secondary);
                row.left() + 18.0 + 10.0
            } else {
                row.left()
            };
            let title_max = close_r.left() - 10.0 - tx;
            let tf = font(size::LG, 600);
            let g = w::trunc(ui, spec.title, tf, k.text_primary, title_max);
            w::put_left(&painter, &g, tx, row.center().y, k.text_primary);
            if let Some(extra) = title_extra {
                let x = tx + g.size().x + 10.0;
                let r = Rect::from_min_max(pos2(x, row.top()), pos2(close_r.left() - 10.0, row.bottom()));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
                extra(&mut child);
            }

            // Body: padding 8 20 16, 12 px gaps, scrolls past the window height.
            let inner = if spec.confirm {
                None
            } else {
                let footer_h = if footer.is_some() { 55.0 } else { 0.0 };
                let room = (max_h - hr.height() - footer_h - 24.0).max(80.0);
                Some(
                    egui::Frame::NONE
                        .inner_margin(Margin { left: 20, right: 20, top: 8, bottom: 16 })
                        .show(ui, |ui| {
                            ui.set_width(width - 40.0);
                            ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                            if let Some(h) = spec.body_height {
                                ui.set_height(h);
                                ui.set_max_height(h);
                                body(ui)
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt(spec.id.with("body"))
                                    .max_height(room)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.set_width(width - 40.0);
                                        body(ui)
                                    })
                                    .inner
                            }
                        })
                        .inner,
                )
            };

            // Footer: divider, faint shade, 12 16 padding, 8 px gaps.
            let mut footer_rect = None;
            if let Some(f) = footer {
                let (fr, _) = ui.allocate_exact_size(vec2(width, 55.0), Sense::hover());
                footer_rect = Some(fr);
                let content = Rect::from_min_max(pos2(fr.left() + 16.0, fr.top() + 13.0), pos2(fr.right() - 16.0, fr.bottom() - 12.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(Layout::left_to_right(Align::Center)));
                child.spacing_mut().item_spacing = vec2(8.0, 0.0);
                f(&mut child);
            }

            let rect = Rect::from_min_max(pos2(left, top), pos2(left + width, ui.min_rect().bottom()));
            let ppp = ctx.pixels_per_point();
            let mut shapes = paint::glass_shapes(ppp, rect, 16.0, Glass::Modal, 1.0);
            if let Some(fr) = footer_rect {
                let shade = Rect::from_min_max(fr.min, rect.max);
                shapes.push(Shape::rect_filled(shade, egui::CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 }, k.footer_shade));
                shapes.push(Shape::hline(fr.left()..=fr.right(), fr.top() + 0.5, egui::Stroke::new(1.0, k.divider)));
            }
            painter.set(bg, Shape::Vec(shapes));
            (inner, rect)
        });
    ctx.move_to_top(area.response.layer_id);

    // Enter: opacity 0 → 1, y 8 → 0, scale .985 → 1. Exit: → y 4, scale .99.
    let (dy, s) = if closing { (4.0 * (1.0 - e), 0.99 + 0.01 * e) } else { (8.0 * (1.0 - e), 0.985 + 0.015 * e) };
    let c = area.response.rect.center();
    let tr = TSTransform::new(vec2((1.0 - s) * c.x, (1.0 - s) * c.y + dy), s);
    ctx.set_transform_layer(area.response.layer_id, tr);
    if !closing {
        ctx.memory_mut(|m| m.set_modal_layer(area.response.layer_id));
    }
    ModalOut { close: close && !closing }
}

fn theme_fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Result of the confirm dialog this frame.
pub enum ConfirmOut {
    None,
    Cancel,
    Confirm,
}

/// `<Confirm>`: title, Cancel, and the action button (danger red or primary).
pub fn confirm(ctx: &Context, title: &str, label: &str, danger: bool, phase: Phase) -> ConfirmOut {
    let id = Id::unique("confirm");
    let mut res = ConfirmOut::None;
    let mut footer = |ui: &mut Ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let b = Btn::new(label).kind(if danger { Kind::DangerSolid } else { Kind::Primary }).show(ui);
            if b.clicked() {
                res = ConfirmOut::Confirm;
            }
            if Btn::new("Cancel").show(ui).clicked() {
                res = ConfirmOut::Cancel;
            }
        });
    };
    let out = modal(ctx, ModalSpec { id, width: 400.0, phase, confirm: true, body_height: None, icon: None, title }, None, |_ui| (), Some(&mut footer));
    if out.close {
        res = ConfirmOut::Cancel;
    }
    res
}

// ── Popover ─────────────────────────────────────────────────────────────────

pub struct PopOut<R> {
    pub inner: R,
    /// Pressed outside, window lost focus or was resized.
    pub dismiss: bool,
}

/// A glass menu under `anchor` (or above it when there's no room), `width` wide.
pub fn popover<R>(ctx: &Context, id: Id, anchor: Rect, width: f32, opened_at: f64, body: impl FnOnce(&mut Ui) -> R) -> PopOut<R> {
    let screen = ctx.content_rect();
    let now = ctx.input(|i| i.time);
    let raw = ((now - opened_at) as f32 / w::T_BASE).clamp(0.0, 1.0);
    if raw < 1.0 {
        ctx.request_repaint();
    }
    let e = ease_out(raw);
    // A fresh layer per opening, so it stacks above a dialog opened after an earlier popover.
    let id = id.with(("layer", opened_at.to_bits()));
    let prev = ctx.memory(|m| m.area_rect(id));
    let h = prev.map_or(0.0, |r| r.height());
    let mut y = anchor.bottom() + 4.0;
    if y + h > screen.bottom() - 8.0 {
        y = (anchor.top() - h - 4.0).max(8.0);
    }
    let x = anchor.left().min(screen.right() - width - 8.0);
    let area = Area::new(id).order(Order::Foreground).fixed_pos(pos2(x, y)).constrain(false).show(ctx, |ui| {
        ui.set_width(width);
        ui.multiply_opacity(e);
        let painter = ui.painter().clone();
        let bg = painter.add(Shape::Noop);
        let top = ui.cursor().top();
        let r = egui::Frame::NONE
            .inner_margin(Margin::same(5))
            .show(ui, |ui| {
                ui.set_width(width - 10.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
                body(ui)
            })
            .inner;
        let rect = Rect::from_min_max(pos2(x, top), pos2(x + width, ui.min_rect().bottom()));
        painter.set(bg, Shape::Vec(paint::glass_shapes(ctx.pixels_per_point(), rect, 10.0, Glass::Menu, 1.0)));
        r
    });
    ctx.move_to_top(area.response.layer_id);
    let c = area.response.rect.center();
    let s = 0.98 + 0.02 * e;
    ctx.set_transform_layer(area.response.layer_id, TSTransform::new(vec2((1.0 - s) * c.x, (1.0 - s) * c.y + 4.0 * (1.0 - e)), s));
    ctx.memory_mut(|m| m.set_modal_layer(area.response.layer_id));
    let rect = area.response.rect;
    let dismiss = ctx.input(|i| {
        let pressed_outside = i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p) && !anchor.contains(p));
        pressed_outside || (!i.focused && !super::shots::active())
    });
    PopOut { inner: area.inner, dismiss: dismiss && now - opened_at > 0.05 }
}

// ── Toasts ──────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    /// Neutral: plain glass.
    Info,
    /// Done / affirmative: green tint.
    Success,
    Error,
    /// Something was deleted: red tint, trash icon.
    Delete,
}

#[derive(Clone, Debug)]
pub enum ToastAction {
    Undo { id: i64, history_id: Option<i64> },
    ViewUpdates,
    /// Undo a portal change by sending this write.
    Portal(crate::portal::PWrite),
}

pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: Option<String>,
    pub action: Option<(String, ToastAction)>,
    born: f64,
    /// Seconds left when paused; deadline when running.
    left: f64,
    deadline: Option<f64>,
    exiting: Option<f64>,
}

#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    seq: u64,
    /// Extra room under the stack: the page's floating button (the stack slides up over it).
    pub inset: f32,
}

pub struct ToastOpts {
    pub kind: ToastKind,
    pub body: Option<String>,
    pub action: Option<(String, ToastAction)>,
    pub ms: Option<u64>,
}

impl Default for ToastOpts {
    fn default() -> Self {
        ToastOpts { kind: ToastKind::Info, body: None, action: None, ms: None }
    }
}

impl Toasts {
    pub fn push(&mut self, now: f64, title: impl Into<String>, o: ToastOpts) {
        let title = title.into();
        self.seq += 1;
        let same = |x: &Toast| x.action.is_none() && o.action.is_none() && x.title == title && x.body == o.body;
        for x in self.list.iter_mut().filter(|x| x.exiting.is_none() && same(x)) {
            x.exiting = Some(now);
        }
        // Keep at most 3 others (4 with the new one).
        let live: Vec<usize> = self.list.iter().enumerate().filter(|(_, x)| x.exiting.is_none()).map(|(i, _)| i).collect();
        if live.len() > 3 {
            for &i in &live[..live.len() - 3] {
                self.list[i].exiting = Some(now);
            }
        }
        let ms = o.ms.unwrap_or(match (o.kind, o.action.is_some()) {
            (ToastKind::Error, _) => 8000,
            (_, true) => 5000,
            _ => 3500,
        });
        self.list.push(Toast {
            id: self.seq,
            kind: o.kind,
            title,
            body: o.body,
            action: o.action,
            born: now,
            left: ms as f64 / 1000.0,
            deadline: Some(now + ms as f64 / 1000.0),
            exiting: None,
        });
    }

    /// Draws the stack; returns an action whose button was pressed.
    pub fn show(&mut self, ctx: &Context) -> Option<ToastAction> {
        let now = ctx.input(|i| i.time);
        self.list.retain(|x| x.exiting.is_none_or(|e| now - e < 0.16));
        if self.list.is_empty() {
            return None;
        }
        let screen = ctx.content_rect();
        let k = t();
        let mut fired = None;
        let mut bottom = screen.bottom() - 16.0 - self.inset;
        let mut next_wake = f64::INFINITY;
        let n = self.list.len();
        for i in (0..n).rev() {
            let x = &mut self.list[i];
            let tid = Id::unique(("toast", x.id));
            // Size: icon, text column (wraps at the max width), action, close.
            let icon_w = if x.kind == ToastKind::Info { 0.0 } else { 16.0 };
            let action_w = x.action.as_ref().map(|(l, _)| ctx.fonts_mut(|f| f.layout_no_wrap(l.clone(), font(size::SM, 500), k.text_primary).size().x) + 20.0 + 12.0).unwrap_or(0.0);
            let fixed = 12.0 + icon_w + 12.0 + 12.0 + action_w + 34.0 + 12.0;
            let title_w = ctx.fonts_mut(|f| f.layout_no_wrap(x.title.clone(), font(size::BASE, 500), k.text_primary).size().x);
            let body_w = x.body.as_ref().map_or(0.0, |b| ctx.fonts_mut(|f| f.layout_no_wrap(b.clone(), font(size::SM, 400), k.text_secondary).size().x));
            let width = (fixed + title_w.max(body_w)).clamp(320.0, 520.0).min(screen.width() - 32.0);
            let text_w = width - fixed;
            let title_g = ctx.fonts_mut(|f| {
                let mut job = egui::text::LayoutJob::simple(x.title.clone(), font(size::BASE, 500), k.text_primary, text_w);
                job.wrap.break_anywhere = true;
                f.layout_job(job)
            });
            let body_g = x.body.as_ref().map(|b| {
                ctx.fonts_mut(|f| {
                    let mut job = egui::text::LayoutJob::simple(b.clone(), font(size::SM, 400), k.text_secondary, text_w);
                    job.wrap.break_anywhere = true;
                    f.layout_job(job)
                })
            });
            let text_h = title_g.size().y + body_g.as_ref().map_or(0.0, |g| g.size().y);
            let height = (text_h.max(34.0) + 24.0).round();
            let target = bottom - height;
            // Layout animation: slide to the new slot.
            let y = ctx.animate_value_with_time(tid.with("y"), target, 0.24);
            bottom = target - 8.0;
            let enter = ease_out(((now - x.born) as f32 / 0.24).clamp(0.0, 1.0));
            let exit = x.exiting.map(|e| ((now - e) as f32 / 0.16).clamp(0.0, 1.0)).unwrap_or(0.0);
            let opacity = enter * (1.0 - exit);
            let dy = 12.0 * (1.0 - enter);
            let dx = 24.0 * exit;
            let pos = pos2(screen.right() - 16.0 - width + dx, y + dy);
            let rect = Rect::from_min_size(pos, vec2(width, height));
            let mut hovered = false;
            // Above every dialog, whenever it opened.
            let area = Area::new(tid).order(Order::Tooltip).fixed_pos(pos).interactable(x.exiting.is_none()).constrain(false).show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                let s = 0.98 + 0.02 * enter;
                let _ = s;
                let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::hover());
                hovered = resp.contains_pointer();
                paint::glass(ui.painter(), r, 12.0, Glass::Toast, 1.0);
                // Tint by kind: the colour fades from the icon side across the toast.
                let tint = match x.kind {
                    ToastKind::Success => Some(k.success),
                    ToastKind::Error | ToastKind::Delete => Some(k.danger),
                    ToastKind::Info => None,
                };
                if let Some(c) = tint {
                    let (a0, a1) = if dark() { (0.24, 0.05) } else { (0.15, 0.03) };
                    let (l, wd) = (r.left(), r.width().max(1.0));
                    paint::rounded_mesh(ui.painter(), r, 12.0, &|q| {
                        let u = ((q.x - l) / wd).clamp(0.0, 1.0);
                        super::theme::with_alpha(c, a0 + (a1 - a0) * u)
                    });
                }
                let p = ui.painter();
                let mut cx = r.left() + 12.0;
                match x.kind {
                    ToastKind::Success => w::icon(p, pos2(cx + 8.0, r.center().y), 16.0, Icon::Check, k.success),
                    ToastKind::Error => w::icon(p, pos2(cx + 8.0, r.center().y), 16.0, Icon::X, k.danger),
                    ToastKind::Delete => w::icon(p, pos2(cx + 8.0, r.center().y), 16.0, Icon::Trash, k.danger),
                    ToastKind::Info => {}
                }
                cx += icon_w + 12.0;
                let ty = r.center().y - text_h / 2.0;
                p.galley(pos2(cx, ty), title_g.clone(), k.text_primary);
                if let Some(g) = &body_g {
                    p.galley(pos2(cx, ty + title_g.size().y), g.clone(), k.text_secondary);
                }
                let close_r = Rect::from_center_size(pos2(r.right() - 12.0 - 17.0, r.center().y), vec2(34.0, 34.0));
                let cl = TbBtn::new(Icon::X).icon_size(14.0).show_at(ui, close_r, tid.with("x"));
                let mut act = None;
                if let Some((label, a)) = &x.action {
                    let bw = Btn::new(label).sm().kind(Kind::Ghost).measure(ui);
                    let br = Rect::from_min_size(pos2(close_r.left() - 12.0 - bw, r.center().y - 13.0), vec2(bw, 26.0));
                    if Btn::new(label).sm().kind(Kind::Ghost).id(tid.with("a")).show_at(ui, br).clicked() {
                        act = Some(a.clone());
                    }
                }
                (cl.clicked(), act)
            });
            ctx.move_to_top(area.response.layer_id);
            let (closed, act) = area.inner;
            if x.exiting.is_none() {
                if let Some(a) = act {
                    fired = Some(a);
                    x.exiting = Some(now);
                } else if closed {
                    x.exiting = Some(now);
                }
            }
            // Pause while hovered; resume with at least 0.8 s left.
            if x.exiting.is_none() {
                match (hovered, x.deadline) {
                    (true, Some(d)) => {
                        x.left = d - now;
                        x.deadline = None;
                    }
                    (false, None) => x.deadline = Some(now + x.left.max(0.8)),
                    _ => {}
                }
                if let Some(d) = x.deadline {
                    if now >= d {
                        x.exiting = Some(now);
                    } else {
                        next_wake = next_wake.min(d - now);
                    }
                }
            }
            if enter < 1.0 || x.exiting.is_some() {
                ctx.request_repaint();
            }
        }
        if next_wake.is_finite() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next_wake));
        }
        fired
    }

}

// ── Tooltip ─────────────────────────────────────────────────────────────────

#[derive(Default)]
pub struct TipHost {
    current: Option<(Id, f64)>,
    /// Hidden by a press until the pointer moves to another element.
    suppressed: Option<Id>,
}

impl TipHost {
    pub fn show(&mut self, ctx: &Context) {
        let req = w::take_tip();
        let now = ctx.input(|i| i.time);
        let (pressed, wheel, focused) = ctx.input(|i| (i.pointer.any_down(), i.raw.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })), i.focused));
        let Some(req) = req else {
            self.current = None;
            self.suppressed = None;
            return;
        };
        if self.suppressed.is_some_and(|s| s != req.id) {
            self.suppressed = None;
        }
        if pressed || wheel || !focused {
            self.suppressed = Some(req.id);
            self.current = None;
            return;
        }
        if self.suppressed == Some(req.id) {
            return;
        }
        let since = match self.current {
            Some((id, t0)) if id == req.id => t0,
            _ => {
                self.current = Some((req.id, now));
                now
            }
        };
        let wait = 0.5 - (now - since);
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        let shown_for = (-wait) as f32;
        let a = (shown_for / w::T_FAST).clamp(0.0, 1.0);
        if a < 1.0 {
            ctx.request_repaint();
        }
        let k = t();
        let screen = ctx.content_rect();
        let layer = LayerId::new(Order::Debug, Id::unique("tooltip"));
        let mut p = ctx.layer_painter(layer);
        p.set_opacity(a);
        let g = ctx.fonts_mut(|f| {
            let mut job = egui::text::LayoutJob::simple(req.text.clone(), font(size::SM, 500), k.text_inverse, 320.0 - 16.0);
            job.wrap.break_anywhere = false;
            f.layout_job(job)
        });
        let kbd_g = req.kbd.map(|s| ctx.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font(size::XS2, 500), k.text_inverse)));
        let kbd_w = kbd_g.as_ref().map_or(0.0, |g| (g.size().x + 10.0).max(18.0));
        let wdt = 8.0 + g.size().x + if kbd_g.is_some() { 8.0 + kbd_w } else { 0.0 } + 8.0;
        let hgt = (g.size().y.max(if kbd_g.is_some() { 18.0 } else { 0.0 }) + 10.0).round();
        let below = req.rect.top() < 48.0;
        let cx = req.rect.center().x;
        let mut x = cx - wdt / 2.0;
        x = x.min(screen.right() - 8.0 - wdt).max(8.0);
        let y = if below { req.rect.bottom() + 6.0 } else { req.rect.top() - 6.0 - hgt };
        let r = Rect::from_min_size(pos2(x.round(), y.round()), vec2(wdt, hgt));
        if dark() {
            paint::shadow(&p, r, 7.0, 2.0, 4.0, 0.0, rgba(0, 0, 0, 0.30));
            paint::shadow(&p, r, 7.0, 8.0, 20.0, -6.0, rgba(0, 0, 0, 0.45));
        } else {
            paint::shadow(&p, r, 7.0, 1.0, 2.0, 0.0, k.shadow(0.06));
            paint::shadow(&p, r, 7.0, 6.0, 16.0, -4.0, k.shadow(0.12));
        }
        w::fill(&p, r, 7.0, k.surface_inverse);
        p.galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g.clone(), k.text_inverse);
        if let Some(kg) = kbd_g {
            let kr = Rect::from_min_size(pos2(r.left() + 8.0 + g.size().x + 8.0, r.center().y - 9.0), vec2(kbd_w, 18.0));
            w::fill(&p, kr, 4.0, rgba(127, 127, 127, 0.18));
            let c = k.text_inverse.gamma_multiply(0.7);
            p.galley(kr.center() - kg.size() / 2.0, kg, c);
        }
    }
}
