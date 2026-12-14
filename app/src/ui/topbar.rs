//! The top bar (brand, page tabs, filters, tool buttons), its two menus and the selection bar.

use egui::emath::TSTransform;
use egui::{pos2, vec2, Area, Color32, Context, Id, Order, Rect, Sense, Ui};

use super::icons::{self, Icon};
use super::overlay;
use super::paint::{self, Glass};
use super::shoplist::{Pick, ShopList};
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Btn, Kind, TbBtn};
use super::{App, DialogKind, Menu, Sort};
use crate::settings::Theme;
use crate::updater::Status;

pub fn narrow(width: f32) -> bool {
    width < 760.0
}

/// `tabs`: the page tabs show (portal on); `filters`: the Events filters show.
/// Narrow, each gets a row of its own under the brand and tools.
pub fn height(width: f32, tabs: bool, filters: bool) -> f32 {
    if narrow(width) {
        8.0 + 34.0 + if tabs { 6.0 + 34.0 } else { 0.0 } + if filters { 6.0 + 26.0 } else { 0.0 } + 8.0
    } else {
        52.0
    }
}

/// `.btn.btn--sm.filter-btn`: a label, or a picked shop (the whole button in the shop's
/// colour, like its badge), then a chevron.
pub(super) fn filter_btn(ui: &mut Ui, id: Id, x: f32, cy: f32, label: Option<&str>, pill: Option<(&str, Color32)>, open: bool) -> (egui::Response, Rect) {
    let k = t();
    let (text, lf) = match pill {
        Some((name, _)) => (name, font(size::SM, 600)),
        None => (label.unwrap_or(""), font(size::SM, 500)),
    };
    let content_w = w::galley_w(ui, text, lf.clone());
    let wdt = (10.0 + content_w + 6.0 + 13.0 + 10.0).min(220.0).ceil();
    let rect = Rect::from_min_size(pos2(x, cy - 13.0), vec2(wdt, 26.0));
    let resp = ui.interact(rect, id, Sense::click());
    let h = w::anim(ui, id.with("h"), resp.hovered() || open, w::T_FAST);
    let p = ui.painter();
    let fg = if let Some((_, color)) = pill {
        let (fg, bg, rg) = w::pill_colors(color);
        // Hover deepens the tint a little.
        let bg = super::theme::lerp(bg, super::theme::with_alpha(color, if super::theme::dark() { 0.36 } else { 0.20 }), h);
        w::fill(p, rect, 8.0, bg);
        w::ring(p, rect, 8.0, 1.0, rg);
        fg
    } else {
        w::fill(p, rect, 8.0, super::theme::lerp(k.control_bg, k.control_bg_hover, h));
        w::ring(p, rect, 8.0, 1.0, k.control_border);
        w::top_line(p, rect, 8.0, k.highlight_top);
        k.text_primary
    };
    let cx = rect.left() + 10.0;
    let max = rect.right() - 10.0 - 13.0 - 6.0 - cx;
    let g = w::trunc(ui, text, lf, fg, max);
    w::put_left(p, &g, cx, cy, fg);
    let chev = if pill.is_some() { fg } else { k.text_tertiary };
    w::icon(p, pos2(cx + g.size().x + 6.0 + 6.5, cy), 13.0, Icon::ChevronDown, chev);
    (resp, rect)
}

impl App {
    pub(super) fn topbar(&mut self, ui: &mut Ui, screen: Rect, top_h: f32) {
        let ctx = ui.ctx().clone();
        let k = t();
        let width = screen.width();
        let nar = narrow(width);
        let row1 = if nar {
            Rect::from_min_max(pos2(screen.left() + 8.0, screen.top() + 8.0), pos2(screen.right() - 8.0, screen.top() + 42.0))
        } else {
            Rect::from_min_max(pos2(screen.left() + 16.0, screen.top()), pos2(screen.right() - 12.0, screen.top() + top_h))
        };
        let cy = row1.center().y;
        let p = ui.painter().clone();

        // Brand.
        let logo = Rect::from_center_size(pos2(row1.left() + 11.0, cy), vec2(22.0, 22.0));
        icons::logo(&p, logo);
        let mut x = logo.right();
        if width >= 1080.0 {
            // Business name above "Event Tracker"; with no name, "Event Tracker" alone.
            match self.settings.business() {
                Some(b) => {
                    let g1 = w::trunc(ui, b, font(size::BASE, 600), k.text_primary, 220.0);
                    let g2 = w::text(ui, "Event Tracker", font(size::XS, 400), k.text_tertiary);
                    let h = g1.size().y + g2.size().y;
                    let top = cy - h / 2.0;
                    p.galley(pos2(x + 10.0, top), g1.clone(), k.text_primary);
                    p.galley(pos2(x + 10.0, top + g1.size().y), g2.clone(), k.text_tertiary);
                    x += 10.0 + g1.size().x.max(g2.size().x);
                }
                None => {
                    let g = w::text(ui, "Event Tracker", font(size::MD, 600), k.text_primary);
                    w::put_left(&p, &g, x + 10.0, cy, k.text_primary);
                    x += 10.0 + g.size().x;
                }
            }
        }
        // Page switch (portal turned on, more than one tab shown).
        let tabs_on = self.tabs_on();
        if tabs_on {
            let pages = self.pages();
            let sel = pages.iter().position(|p| *p == self.page).unwrap_or(0);
            let (tx0, tcy) = if nar { (screen.left() + 8.0, row1.bottom() + 6.0 + 17.0) } else { (x + if width >= 1080.0 { 20.0 } else { 12.0 }, cy) };
            let labels: Vec<&str> = pages.iter().map(|p| p.label()).collect();
            let keys: Vec<&'static str> = pages.iter().map(|p| p.key_label()).collect();
            let (hit, r) = w::tabs_neu(ui, Id::unique("pages"), tx0, tcy, &labels, sel, &keys);
            if let Some(i) = hit {
                self.set_page(&ctx, pages[i]);
            }
            if !nar {
                x = r.right();
            }
        }
        let events = self.page == super::Page::Events;

        // Right side: the tool buttons (new entries come from the page's floating button).
        let has_update = self.upd.check.as_ref().is_some_and(|c| c.status == Status::Available);
        let dark = self.settings.theme == Theme::Dark;
        let tools: [(Icon, &str); 6] = [
            (Icon::History, "History"),
            (Icon::Store, "Shops"),
            (Icon::Database, "Backup & export"),
            (if dark { Icon::Sun } else { Icon::Moon }, if dark { "Light theme" } else { "Dark theme" }),
            (Icon::Download, if has_update { "Update available" } else { "Updates" }),
            (Icon::Gear, "Settings"),
        ];
        let tools_w = 6.0 * 34.0 + 5.0 * 2.0;
        let mut tx = row1.right() - tools_w;
        for (i, (icon, tip)) in tools.iter().enumerate() {
            let r = Rect::from_min_size(pos2(tx, cy - 17.0), vec2(34.0, 34.0));
            let resp = TbBtn::new(*icon).icon_size(18.0).show_at(ui, r, Id::unique(("tool", i)));
            w::tip(&resp, tip, None);
            if i == 4 && has_update {
                let c = pos2(r.right() - 7.0 - 3.5, r.top() + 7.0 + 3.5);
                p.circle_filled(c, 5.5, k.bg_canvas);
                p.circle_filled(c, 3.5, k.accent_solid);
            }
            if resp.clicked() {
                match i {
                    0 => self.open(&ctx, DialogKind::History),
                    1 => self.open(&ctx, DialogKind::Shops),
                    2 => self.open(&ctx, DialogKind::Data),
                    3 => self.set_theme(&ctx, if dark { Theme::Light } else { Theme::Dark }),
                    4 => self.open(&ctx, DialogKind::Updates),
                    _ => self.open(&ctx, DialogKind::Settings),
                }
            }
            tx += 36.0;
        }

        if !events {
            return;
        }
        // Filters: after the brand, or on their own row when narrow.
        let tabs_h = if tabs_on { 6.0 + 34.0 } else { 0.0 };
        let (fx, fcy) = if nar { (screen.left() + 8.0, row1.bottom() + tabs_h + 6.0 + 13.0) } else { (x + 12.0 + if width >= 1080.0 { 12.0 } else { 0.0 }, cy) };
        let picked = self.shop_filter.and_then(|id| self.model.shops.iter().find(|s| s.id == id)).map(|s| (s.name.clone(), w::shop_color(&s.color)));
        let shop_open = self.menu.is_some_and(|m| m.0 == Menu::Shop);
        let (sr, srect) = filter_btn(
            ui,
            Id::unique("filter-shop"),
            fx,
            fcy,
            picked.is_none().then_some("All shops"),
            picked.as_ref().map(|(n, c)| (n.as_str(), *c)),
            shop_open,
        );
        let sort_open = self.menu.is_some_and(|m| m.0 == Menu::Sort);
        let (so, sorect) = filter_btn(ui, Id::unique("filter-sort"), srect.right() + 6.0, fcy, Some(self.sort.label()), None, sort_open);
        self.shop_btn_rect = srect;
        self.sort_btn_rect = sorect;
        let now = ctx.input(|i| i.time);
        if sr.clicked() {
            self.menu = if shop_open { None } else { Some((Menu::Shop, now)) };
            self.menu_anchor = srect;
            self.menu_list = ShopList::new("menu-shops");
        }
        if so.clicked() {
            self.menu = if sort_open { None } else { Some((Menu::Sort, now)) };
            self.menu_anchor = sorect;
        }
        if self.shop_filter.is_some() || self.sort != Sort::Newest {
            let b = Btn::new("Reset").sm().kind(Kind::Ghost);
            let bw = b.measure(ui);
            let r = Rect::from_min_size(pos2(sorect.right() + 6.0, fcy - 13.0), vec2(bw, 26.0));
            if b.id("filter-reset").show_at(ui, r).clicked() {
                self.set_filter(None, Sort::Newest);
            }
        }
    }

    /// The top bar's popovers (drawn after the dialogs so they sit above everything).
    pub(super) fn menus(&mut self, ctx: &Context) {
        let Some((menu, at)) = self.menu else { return };
        let k = t();
        match menu {
            Menu::Shop => {
                let used: Vec<crate::db::Shop> = self.model.shops.iter().filter(|s| s.total_events > 0).cloned().collect();
                let sel = super::shoplist::Selected::Filter(self.shop_filter);
                let list = &mut self.menu_list;
                let out = overlay::popover(ctx, Id::unique("pop-shop"), self.menu_anchor, 260.0, at, |ui| list.show(ui, &used, sel, false, true, "Search shops", 320.0));
                if let Some(p) = out.inner {
                    self.menu = None;
                    let f = match p {
                        Pick::Shop(id, ..) => Some(id),
                        _ => None,
                    };
                    let s = self.sort;
                    self.set_filter(f, s);
                } else if out.dismiss {
                    self.menu = None;
                }
            }
            Menu::Pill(shop) => {
                let only = self.shop_filter != Some(shop);
                let name = self.model.shops.iter().find(|s| s.id == shop).map(|s| s.name.clone()).unwrap_or_default();
                let label = if only { format!("Show only {name}") } else { "Show all shops".to_string() };
                let wdt = (w::galley_w_ctx(ctx, &label, font(size::BASE, 400)) + 2.0 * 10.0 + 10.0).clamp(160.0, 280.0);
                let mut go = false;
                let out = overlay::popover(ctx, Id::unique("pop-pill"), self.menu_anchor, wdt, at, |ui| {
                    let (r, resp) = w::menu_row(ui, Id::unique("pill-only"), wdt - 10.0, false);
                    let g = w::trunc(ui, &label, font(size::BASE, 400), k.text_primary, r.width() - 20.0);
                    w::put_left(ui.painter(), &g, r.left() + 10.0, r.center().y, k.text_primary);
                    go = resp.clicked();
                });
                if go {
                    self.menu = None;
                    let s = self.sort;
                    self.set_filter(only.then_some(shop), s);
                } else if out.dismiss {
                    self.menu = None;
                }
            }
            Menu::Sort => {
                let mut picked = None;
                let cur = self.sort;
                let out = overlay::popover(ctx, Id::unique("pop-sort"), self.menu_anchor, 180.0, at, |ui| {
                    for (s, label) in Sort::ALL {
                        let (r, resp) = w::menu_row(ui, Id::unique(("sort", label)), 170.0, false);
                        if cur == s {
                            w::icon(ui.painter(), pos2(r.left() + 8.0 + 7.5, r.center().y), 14.0, Icon::Check, k.text_secondary);
                        }
                        let g = w::text(ui, label, font(size::BASE, 400), k.text_primary);
                        w::put_left(ui.painter(), &g, r.left() + 8.0 + 15.0 + 10.0, r.center().y, k.text_primary);
                        if resp.clicked() {
                            picked = Some(s);
                        }
                    }
                });
                if let Some(s) = picked {
                    self.menu = None;
                    let f = self.shop_filter;
                    self.set_filter(f, s);
                } else if out.dismiss {
                    self.menu = None;
                }
            }
        }
    }
}

pub enum BatchAct {
    Done,
    Delete,
    Clear,
}

/// `.batchbar`: "<n> selected", Done, Delete, ×; pops in at the bottom centre.
pub fn batch(ctx: &Context, n: usize, any_pending: bool, e: f32, act: &mut Option<BatchAct>) {
    let k = t();
    let screen = ctx.content_rect();
    let label = format!("{n} selected");
    let count_w = ctx.fonts_mut(|f| f.layout_no_wrap(label.clone(), num(size::BASE, 500), k.text_primary).size().x);
    let done = Btn::new("Done").icon(Icon::Check, 14.0).kind(Kind::Done).sm();
    let del = Btn::new("Delete").icon(Icon::Trash, 14.0).kind(Kind::Danger).sm();
    let measure = |b: &Btn| b.measure_ctx(ctx);
    let (dw, xw) = (if any_pending { measure(&done) } else { 0.0 }, measure(&del));
    let wdt = 14.0 + count_w + 8.0 + 8.0 + if any_pending { dw + 8.0 } else { 0.0 } + xw + 8.0 + 34.0 + 6.0;
    let rect = Rect::from_min_size(pos2((screen.center().x - wdt / 2.0).round(), screen.bottom() - 20.0 - 46.0), vec2(wdt.ceil(), 46.0));
    let area = Area::new(Id::unique("batchbar")).order(Order::Middle).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        ui.multiply_opacity(e);
        let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        paint::glass(ui.painter(), r, 12.0, Glass::Toast, 1.0);
        let g = w::text(ui, &label, num(size::BASE, 500), k.text_primary);
        w::put_left(ui.painter(), &g, r.left() + 14.0, r.center().y, k.text_primary);
        let mut x = r.left() + 14.0 + count_w + 8.0 + 8.0;
        if any_pending {
            let br = Rect::from_min_size(pos2(x, r.center().y - 13.0), vec2(dw, 26.0));
            if Btn::new("Done").icon(Icon::Check, 14.0).kind(Kind::Done).sm().id("batch-done").show_at(ui, br).clicked() {
                *act = Some(BatchAct::Done);
            }
            x += dw + 8.0;
        }
        let br = Rect::from_min_size(pos2(x, r.center().y - 13.0), vec2(xw, 26.0));
        if Btn::new("Delete").icon(Icon::Trash, 14.0).kind(Kind::Danger).sm().id("batch-del").show_at(ui, br).clicked() {
            *act = Some(BatchAct::Delete);
        }
        x += xw + 8.0;
        let cr = Rect::from_min_size(pos2(x, r.center().y - 17.0), vec2(34.0, 34.0));
        let c = TbBtn::new(Icon::X).icon_size(15.0).show_at(ui, cr, Id::unique("batch-clear"));
        w::tip(&c, "Clear selection", Some("Esc"));
        if c.clicked() {
            *act = Some(BatchAct::Clear);
        }
    });
    let c = area.response.rect.center();
    let s = 0.98 + 0.02 * e;
    ctx.set_transform_layer(area.response.layer_id, TSTransform::new(vec2((1.0 - s) * c.x, (1.0 - s) * c.y + 4.0 * (1.0 - e)), s));
}
