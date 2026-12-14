//! The floating button at each page's bottom right. Events and Warranty log: + (a new entry).
//! Price list: search. Pressing it glides the button up to the search box, stretching into it
//! on the way, and hands the box the keyboard. Add sale has none (it is a form already).

use egui::{pos2, vec2, Area, Context, Id, LayerId, Order, Rect, Sense};

use super::icons::Icon;
use super::paint;
use super::theme::{self, rgba, t};
use super::widgets as w;
use super::{App, DialogKind, Page};

/// The button's diameter and its distance from the panel's corner.
pub const SIZE: f32 = 52.0;
const MARGIN: f32 = 20.0;
/// Room kept free under a list's last row, so it can scroll out from under the button.
pub const CLEARANCE: f32 = SIZE + MARGIN + 12.0;
/// How far toasts move up while the button shows, so they stack above it.
const TOAST_LIFT: f32 = SIZE + MARGIN - 6.0;
/// The glide into the search box.
const GLIDE: f64 = 0.52;

#[derive(Default)]
pub struct Fab {
    /// Search glide: started at, from (the button), to (the search box), keyboard handed over.
    glide: Option<(f64, Rect, Rect, bool)>,
    /// The icon last shown, kept while the button fades out.
    icon: Option<Icon>,
    /// Where the button sat last frame, while it was showing.
    rect: Option<Rect>,
}

impl App {
    /// What the page's button is now: icon, name, shortcut.
    fn fab_kind(&self) -> Option<(Icon, &'static str, &'static str)> {
        if self.fab.glide.is_some() {
            return None;
        }
        match self.page {
            // Out of the way while the selection bar shows.
            Page::Events if self.ready && self.checked.is_empty() => Some((Icon::Plus, "New entry", "Ctrl N")),
            Page::Warranty if self.pm.account.is_some() => Some((Icon::Plus, "Add item", "Ctrl N")),
            Page::Prices if self.pm.account.is_some() && self.pm.loaded => Some((Icon::Search, "Search", "Ctrl F")),
            _ => None,
        }
    }

    /// Draws the page's button (and the search glide). Returns how far toasts should move up.
    pub(super) fn fab(&mut self, ctx: &Context, panel: Rect) -> f32 {
        let now = ctx.input(|i| i.time);
        let k = t();
        let reduce = w::reduce_motion();
        self.fab_glide(ctx, now);
        let kind = self.fab_kind();
        if let Some((icon, ..)) = kind {
            self.fab.icon = Some(icon);
        }
        let id = Id::unique("fab");
        let shown = ctx.animate_bool_with_time_and_easing(id.with("on"), kind.is_some(), if reduce { 0.0 } else { 0.2 }, w::ease_out);
        let Some(icon) = self.fab.icon.filter(|_| shown > 0.001) else {
            self.fab.rect = None;
            return 0.0;
        };
        // It arrives with each page, a beat after the rows start: a small spring up from 55%.
        let arrive = if reduce { 1.0 } else { (((now - self.page_since - 0.12) / 0.42) as f32).clamp(0.0, 1.0) };
        if arrive < 1.0 {
            ctx.request_repaint();
        }
        let scale = 0.55 + 0.45 * shown * w::ease_spring(arrive);
        let opacity = shown * w::smoothstep(0.0, 0.5, arrive);
        let rect = Rect::from_min_size(pos2(panel.right() - MARGIN - SIZE, panel.bottom() - MARGIN - SIZE), vec2(SIZE, SIZE));
        self.fab.rect = (opacity > 0.5).then_some(rect);
        let pad = 28.0;
        let mut clicked = false;
        Area::new(id)
            .order(Order::Middle)
            .fixed_pos(rect.min - vec2(pad, pad))
            .constrain(false)
            .interactable(kind.is_some() && opacity > 0.5)
            .show(ctx, |ui| {
                ui.allocate_exact_size(rect.size() + vec2(2.0 * pad, 2.0 * pad), Sense::hover());
                let resp = ui.interact(rect, id.with("btn"), Sense::click());
                let h = w::anim(ui, id.with("h"), resp.hovered(), w::T_FAST);
                let d = w::anim(ui, id.with("d"), resp.is_pointer_button_down_on(), w::T_INSTANT);
                // Hover lifts it 2 px; a press sinks it a little.
                let r = Rect::from_center_size(rect.center() - vec2(0.0, 2.0 * h * (1.0 - d)), rect.size() * scale * (1.0 - 0.06 * d));
                let rad = r.width() / 2.0;
                let mut p = ui.painter().clone();
                p.multiply_opacity(opacity);
                paint::shadow(&p, r, rad, 6.0 + 3.0 * h, 18.0 + 6.0 * h, -4.0, k.accent_a(0.40 + 0.16 * h));
                paint::shadow(&p, r, rad, 1.0, 3.0, 0.0, rgba(0, 0, 0, 0.22));
                w::fill(&p, r, rad, theme::lerp(k.accent_solid, k.accent_solid_hover, h));
                w::ring(&p, r, rad, 1.0, rgba(255, 255, 255, 0.08));
                w::top_line(&p, r, rad, rgba(255, 255, 255, 0.24));
                w::icon(&p, r.center(), 22.0 * scale, icon, k.accent_contrast);
                w::focus_ring(&p, &resp, r, rad);
                if let Some((_, tip, key)) = kind {
                    w::tip(&resp, tip, Some(key));
                }
                clicked = resp.clicked();
            });
        if clicked {
            self.fab_press(ctx);
        }
        TOAST_LIFT * shown
    }

    /// The button's action on this page.
    pub(super) fn fab_press(&mut self, ctx: &Context) {
        match self.page {
            Page::Events => self.open(ctx, DialogKind::New),
            Page::Warranty => self.open_product(ctx, None),
            Page::Prices => self.search_glide(ctx),
            Page::Sales => {}
        }
    }

    /// Price list search (the button, or Ctrl F): glide the button into the search box, or
    /// just focus the box when the button isn't there to glide.
    pub(super) fn search_glide(&mut self, ctx: &Context) {
        match (self.fab.rect, self.pl.search_rect) {
            (Some(from), Some(to)) if self.fab.glide.is_none() && !w::reduce_motion() => {
                self.fab.glide = Some((ctx.input(|i| i.time), from, to, false));
                ctx.request_repaint();
            }
            _ => self.pl.focus_search = true,
        }
    }

    /// The glide: the circle travels on a curve (left first, then up), stretches into the
    /// box's shape and takes on its colours; the box gets the keyboard as it lands and the
    /// glide dissolves into it.
    fn fab_glide(&mut self, ctx: &Context, now: f64) {
        let Some((t0, from, to0, handed)) = self.fab.glide else { return };
        let to = self.pl.search_rect.unwrap_or(to0);
        let tt = ((now - t0) / GLIDE).clamp(0.0, 1.0) as f32;
        if tt >= 0.6 && !handed {
            self.pl.focus_search = true;
            self.fab.glide = Some((t0, from, to0, true));
        }
        if tt >= 1.0 || self.page != Page::Prices {
            self.fab.glide = None;
            if !handed && self.page == Page::Prices {
                self.pl.focus_search = true;
            }
            return;
        }
        ctx.request_repaint();
        let k = t();
        let gx = w::ease_out(tt);
        let gy = w::smoothstep(0.0, 1.0, w::ease_out(tt));
        let stretch = w::ease_out(w::smoothstep(0.15, 0.85, tt));
        let skin = w::smoothstep(0.3, 0.8, tt);
        let fade = 1.0 - w::smoothstep(0.8, 1.0, tt);
        let c = pos2(from.center().x + (to.center().x - from.center().x) * gx, from.center().y + (to.center().y - from.center().y) * gy);
        let size = from.size() + (to.size() - from.size()) * stretch;
        let r = Rect::from_center_size(c, size);
        let rad = (SIZE / 2.0 + (to.height() / 2.0 - SIZE / 2.0) * stretch).min(r.height() / 2.0);
        let mut p = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("fab-glide")));
        p.multiply_opacity(fade);
        let lift = 1.0 - skin;
        paint::shadow(&p, r, rad, 6.0 * lift + 1.0, 18.0 * lift + 2.0, -4.0 * lift, k.accent_a(0.40 * lift));
        w::fill(&p, r, rad, theme::lerp(k.accent_solid, paint::neu_colors().0, skin));
        paint::neu_hollow(&p, r, rad, 5.0, skin);
        w::ring(&p, r, rad, 1.0, theme::lerp(rgba(255, 255, 255, 0.08), k.accent_a(0.45), skin));
        let ic = pos2(r.center().x + (r.left() + 17.0 - r.center().x) * stretch, r.center().y);
        w::icon(&p, ic, 22.0 + (14.0 - 22.0) * stretch, Icon::Search, theme::lerp(k.accent_contrast, k.text_tertiary, skin));
    }
}
