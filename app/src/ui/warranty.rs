//! Warranty log (the web portal's `product_tracker`): search, shop filter (with the portal's
//! alias map), status filter, add, edit, Sold/Returned toggles and delete. Deletes and a
//! straight Sold ↔ Returned switch ask first. Status changes and deletes then show at once
//! and offer Undo; the write goes out behind them.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Timelike};
use egui::{pos2, vec2, Align, Context, Id, Key, Layout, Rect, Sense, Stroke, Ui};

use super::datetime;
use super::dialogs::{field_error, field_label, PALETTE};
use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase};
use super::portal_ui::PThen;
use super::shoplist::{Pick, Selected, ShopList};
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Btn, Input, Kind, TbBtn};
use super::{App, DialogKind};
use crate::db::Shop;
use crate::portal::{model, PCmd, PWrite, Product};

const ROW_H: f32 = 46.0;
const HEAD_H: f32 = 32.0;
const STATUS: [&str; 4] = ["Any status", "Unmarked", "Sold", "Returned"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum WlMenu {
    Shop,
    Status,
}

#[derive(Default)]
pub struct Editor {
    /// None = a new item.
    pub id: Option<String>,
    pub track: Option<i64>,
    pub base: String,
    pub shop: Option<String>,
    pub desc: String,
    pub sn: String,
    pub note: String,
    pub when: chrono::NaiveDateTime,
    pub list: ShopList,
    pub focus_list: bool,
    pub focus_desc: bool,
    pub missing_desc: bool,
    /// The open date (true) or time (false) picker: opened at, anchor.
    pub picker: Option<(bool, f64, Rect)>,
    /// First of the month the calendar shows.
    pub cal_month: chrono::NaiveDate,
    /// Screenshot runs: open the date (true) or time picker once the fields are laid out.
    pub shots_picker: Option<bool>,
}

#[derive(Default)]
pub struct WarrantyUi {
    pub q: String,
    pub focus_search: bool,
    shop: Option<String>,
    status: usize,
    menu: Option<(WlMenu, f64, Rect)>,
    shop_list: ShopList,
    /// Optimistic status per id, until the model agrees.
    pub overrides: HashMap<String, String>,
    /// Deleted here, not yet confirmed.
    pub hidden: HashSet<String>,
    /// Just added: flash in.
    pub fresh: HashMap<String, f64>,
    pub saving: bool,
    pub last_write: Option<PWrite>,
    pub ed: Editor,
    highlighted: Option<String>,
    scroll_to: bool,
}

impl WarrantyUi {
    /// Closes an open filter menu; whether one was open.
    pub fn close_menu(&mut self) -> bool {
        self.menu.take().is_some() || self.ed.picker.take().is_some()
    }
}

/// A stable palette colour per shop (aliases share one), FNV-1a over the canonical name.
fn palette_hex(name: &str) -> &'static str {
    let key = model::canonical_shop(name).to_lowercase();
    let h = key.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    PALETTE[(h as usize) % PALETTE.len()]
}

fn shop_color(name: &str) -> egui::Color32 {
    w::shop_color(palette_hex(name))
}

/// The portal's shop names as `Shop`s for the shared searchable list (kept in order).
fn fake_shops(names: &[String]) -> Vec<Shop> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| Shop {
            id: i as i64 + 1,
            name: n.clone(),
            color: palette_hex(n).to_string(),
            created_at: String::new(),
            total_events: (names.len() - i) as i64,
            pending_events: 0,
            last_event_at: None,
        })
        .collect()
}

enum Act {
    Edit(Product),
    Status(Product, &'static str),
    Delete(Product),
    Highlight(String),
}

impl App {
    fn effective_status<'a>(&'a self, p: &'a Product) -> &'a str {
        self.wl.overrides.get(&p.id).map(String::as_str).unwrap_or(p.status.as_str())
    }

    fn wl_view(&self) -> Vec<Product> {
        let words: Vec<String> = self.wl.q.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let want = match self.wl.status {
            1 => Some("unmarked"),
            2 => Some("sold"),
            3 => Some("returned"),
            _ => None,
        };
        self.pm
            .products
            .iter()
            .filter(|p| !self.wl.hidden.contains(&p.id))
            .filter(|p| words.iter().all(|w| p.hay.contains(w.as_str())))
            .filter(|p| self.wl.shop.as_deref().is_none_or(|f| model::shop_matches(&p.shop, f)))
            .filter(|p| want.is_none_or(|s| self.effective_status(p) == s))
            .cloned()
            .collect()
    }

    pub(super) fn warranty_page(&mut self, ui: &mut Ui, panel: Rect) {
        if self.portal_signed_out(ui, panel) {
            return;
        }
        let ctx = ui.ctx().clone();
        let k = t();
        let now = ctx.input(|i| i.time);

        // ── Control row (narrow: search, add and refresh; the filters below) ──
        let narrow = panel.width() < 760.0;
        let cy = panel.top() + 12.0 + 15.0;
        let sw = if narrow { panel.width() - 24.0 - 30.0 - 8.0 - 30.0 - 8.0 } else { 240.0_f32.min(panel.width() * 0.3) };
        let sr = Rect::from_min_size(pos2(panel.left() + 12.0, cy - 15.0), vec2(sw, 30.0));
        let sid = Id::unique("wl-search");
        if std::mem::take(&mut self.wl.focus_search) {
            ctx.memory_mut(|m| m.request_focus(sid));
        }
        let so = Input::new(sid, &mut self.wl.q).placeholder("Search").icon(Icon::Search).show_at(ui, sr);
        let search_focused = so.resp.has_focus();
        let shop_open = self.wl.menu.is_some_and(|m| m.0 == WlMenu::Shop);
        let pill = self.wl.shop.as_ref().map(|s| (s.as_str(), shop_color(s)));
        let (fx, fcy) = if narrow { (panel.left() + 12.0, cy + 38.0) } else { (sr.right() + 8.0, cy) };
        let (sresp, srect) = super::topbar::filter_btn(ui, Id::unique("wl-shop"), fx, fcy, pill.is_none().then_some("All shops"), pill, shop_open);
        let status_open = self.wl.menu.is_some_and(|m| m.0 == WlMenu::Status);
        let (stresp, strect) = super::topbar::filter_btn(ui, Id::unique("wl-status"), srect.right() + 6.0, fcy, Some(STATUS[self.wl.status]), None, status_open);
        if sresp.clicked() {
            self.wl.menu = if shop_open { None } else { Some((WlMenu::Shop, now, srect)) };
            self.wl.shop_list = ShopList::new("wl-shops");
        }
        if stresp.clicked() {
            self.wl.menu = if status_open { None } else { Some((WlMenu::Status, now, strect)) };
        }
        if self.wl.shop.is_some() || self.wl.status != 0 || !self.wl.q.is_empty() {
            let b = Btn::new("Reset").sm().kind(Kind::Ghost);
            let bw = b.measure(ui);
            if b.id("wl-reset").show_at(ui, Rect::from_min_size(pos2(strect.right() + 6.0, fcy - 13.0), vec2(bw, 26.0))).clicked() {
                self.wl.shop = None;
                self.wl.status = 0;
                self.wl.q.clear();
            }
        }
        let rr = Rect::from_min_size(pos2(panel.right() - 12.0 - 30.0, cy - 15.0), vec2(30.0, 30.0));
        self.refresh_btn(ui, rr);

        // ── Columns ──
        let top = panel.top() + 54.0 + if narrow { 38.0 } else { 0.0 };
        let left = panel.left() + 12.0;
        let width = panel.width() - 24.0;
        // Narrow: #, the item (shop and serial underneath) and the status buttons.
        let wd = if narrow {
            [52.0, 0.0, 0.0, (width - 52.0 - 160.0).max(80.0), 0.0, 160.0, 0.0]
        } else {
            let fixed = [64.0, 104.0, 132.0, 0.0, 0.0, 180.0, 72.0];
            let rest = (width - fixed.iter().sum::<f32>()).max(120.0);
            let serial_w = (rest * 0.38).clamp(130.0, 260.0);
            [64.0, 104.0, 132.0, rest - serial_w, serial_w, 180.0, 72.0]
        };
        let mut x = [left; 8];
        for i in 0..7 {
            x[i + 1] = x[i] + wd[i];
        }
        let cell = |i: usize, t0: f32, h: f32| Rect::from_min_max(pos2(x[i], t0), pos2(x[i + 1], t0 + h));
        let head = Rect::from_min_max(pos2(panel.left(), top), pos2(panel.right(), top + HEAD_H));
        let p = ui.painter().clone();
        p.hline(head.left()..=head.right(), head.bottom() - 0.5, Stroke::new(1.0, k.divider));
        let hf = font(size::XS, 600);
        for (i, (label, center)) in [("#", true), ("Date", true), ("Shop", true), ("Item", false), ("Serial", false), ("Status", true)].iter().enumerate() {
            if wd[i] <= 0.0 {
                continue;
            }
            let c = cell(i, head.top(), HEAD_H);
            let g = w::text(ui, label, hf.clone(), k.text_tertiary);
            if *center {
                w::put_center(&p, &g, c.center(), k.text_tertiary);
            } else {
                w::put_left(&p, &g, c.left() + 8.0, c.center().y, k.text_tertiary);
            }
        }
        let body = Rect::from_min_max(pos2(panel.left(), head.bottom()), panel.max);

        // Skeleton until the first full copy arrives.
        if !self.pm.loaded {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            let rows = ((body.height() - 4.0) / ROW_H).ceil() as usize;
            for r in 0..rows.min(14) {
                let t0 = body.top() + 4.0 + r as f32 * ROW_H;
                let c = |i: usize| cell(i, t0, ROW_H);
                w::shimmer(&child, Rect::from_center_size(c(0).center(), vec2(36.0, 10.0)), 5.0);
                if !narrow {
                    w::shimmer(&child, Rect::from_center_size(c(1).center(), vec2(64.0, 10.0)), 5.0);
                    w::shimmer(&child, Rect::from_center_size(c(2).center(), vec2(80.0, 20.0)), 6.0);
                }
                w::shimmer(&child, Rect::from_min_size(pos2(c(3).left() + 8.0, c(3).center().y - 5.0), vec2((c(3).width() - 40.0).max(0.0) * (0.55 + 0.3 * ((r * 7 % 5) as f32 / 5.0)), 10.0)), 5.0);
                if !narrow {
                    w::shimmer(&child, Rect::from_min_size(pos2(c(4).left() + 8.0, c(4).center().y - 5.0), vec2((c(4).width() - 40.0).max(0.0) * (0.3 + 0.4 * ((r * 3 % 4) as f32 / 4.0)), 10.0)), 5.0);
                }
                w::shimmer(&child, Rect::from_center_size(c(5).center(), vec2(130.0, 22.0)), 7.0);
            }
            self.wl_menus(&ctx);
            return;
        }

        let view = self.wl_view();
        if view.is_empty() {
            let g = w::text(ui, if self.pm.products.is_empty() { "No items yet" } else { "No matches" }, font(size::BASE, 400), k.text_tertiary);
            w::put_center(&p, &g, body.center(), k.text_tertiary);
            self.wl_menus(&ctx);
            return;
        }

        // Keyboard: ↑↓ move, Enter edits, Delete deletes, / searches.
        let mut acts: Vec<Act> = Vec::new();
        let keys_ok = !self.any_dialog() && !self.any_confirm() && self.wl.menu.is_none() && !ctx.egui_wants_keyboard_input();
        if keys_ok {
            let at = self.wl.highlighted.as_ref().and_then(|h| view.iter().position(|p| &p.id == h));
            let mv = |d: isize| -> Option<String> {
                let i = at.map_or(0, |a| (a as isize + d).clamp(0, view.len() as isize - 1) as usize);
                view.get(i).map(|p| p.id.clone())
            };
            let pressed = |key: Key| ctx.input(|i| i.key_pressed(key) && !i.modifiers.ctrl && !i.modifiers.alt);
            if pressed(Key::ArrowDown) {
                self.wl.highlighted = mv(if at.is_some() { 1 } else { 0 });
                self.wl.scroll_to = true;
            } else if pressed(Key::ArrowUp) {
                self.wl.highlighted = mv(if at.is_some() { -1 } else { 0 });
                self.wl.scroll_to = true;
            } else if pressed(Key::Enter) {
                if let Some(a) = at {
                    acts.push(Act::Edit(view[a].clone()));
                }
            } else if pressed(Key::Delete) {
                if let Some(a) = at {
                    acts.push(Act::Delete(view[a].clone()));
                }
            }
        } else if search_focused && ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            ctx.memory_mut(|m| m.surrender_focus(sid));
            self.wl.highlighted = view.first().map(|p| p.id.clone());
        }

        // ── Rows (virtualized) ──
        let n = view.len();
        let scroll_to = if std::mem::take(&mut self.wl.scroll_to) { self.wl.highlighted.as_ref().and_then(|h| view.iter().position(|p| &p.id == h)) } else { None };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("wl-body"));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let since = self.page_since;
        let reduce = w::reduce_motion();
        let this = &*self;
        egui::ScrollArea::vertical().id_salt("wl-scroll").auto_shrink([false, false]).show_viewport(&mut child, |ui, vp| {
            ui.set_height(4.0 + n as f32 * ROW_H + super::fab::CLEARANCE);
            ui.set_width(body.width());
            let origin = ui.max_rect().min;
            if let Some(i) = scroll_to {
                ui.scroll_to_rect(Rect::from_min_size(pos2(origin.x, origin.y + 4.0 + i as f32 * ROW_H), vec2(body.width(), ROW_H)), None);
            }
            let first = (((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize).saturating_sub(2);
            let last = (((vp.bottom() - 4.0) / ROW_H).ceil().max(0.0) as usize + 2).min(n);
            let dx = origin.x - body.left();
            let first_visible = ((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize;
            for (i, pr) in view.iter().enumerate().take(last).skip(first) {
                let rtop = origin.y + 4.0 + i as f32 * ROW_H;
                let rr = Rect::from_min_max(pos2(origin.x + 8.0, rtop), pos2(origin.x + body.width() - 8.0, rtop + ROW_H));
                // Entrance cascade after opening the page; a flash for a just-added row.
                let (mut alpha, mut dy) = (1.0, 0.0);
                if !reduce {
                    let j = i.saturating_sub(first_visible).min(14) as f64;
                    // The same arrival as the Price list's List | Grid switch.
                    let tt = ((now - since - j * 0.035) / 0.5).clamp(0.0, 1.0) as f32;
                    if tt < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    alpha = w::smoothstep(0.0, 0.85, tt);
                    dy = 10.0 * (1.0 - w::ease_out(tt));
                }
                let mut flash = 0.0;
                if let Some(&t0) = this.wl.fresh.get(&pr.id) {
                    let a = (now - t0) as f32;
                    flash = 1.0 - w::ease_out((a / 1.6).clamp(0.0, 1.0));
                    if a < 1.6 {
                        ui.ctx().request_repaint();
                    }
                }
                let paint_r = rr.translate(vec2(0.0, dy));
                let resp = ui.interact(rr, Id::unique(("wl-row", &pr.id)), Sense::click());
                let hovered = resp.hovered() || resp.contains_pointer();
                let hl = this.wl.highlighted.as_deref() == Some(pr.id.as_str());
                let mut pt = ui.painter().clone();
                pt.multiply_opacity(alpha * if pr.pending { 0.7 } else { 1.0 });
                // Sold rows tint green and returned rows red, so unmarked rows stand out plain.
                let tint = status_tint(this.effective_status(pr));
                let prev_tint = i.checked_sub(1).and_then(|j| view.get(j)).and_then(|q| status_tint(this.effective_status(q)));
                if let Some(c) = tint {
                    w::fill(&pt, paint_r.shrink2(vec2(0.0, 1.5)), 8.0, c);
                }
                if hl {
                    w::fill(&pt, paint_r, 8.0, k.state_selected);
                    w::ring(&pt, paint_r, 8.0, 1.0, k.state_selected_border);
                } else if hovered {
                    w::fill(&pt, paint_r, 8.0, k.state_hover);
                }
                if flash > 0.0 {
                    w::fill(&pt, paint_r, 8.0, k.accent_a(0.14 * flash));
                }
                if i > 0 && !hovered && !hl && tint.is_none() && prev_tint.is_none() {
                    pt.hline((rr.left() + 12.0)..=(rr.right() - 12.0), rtop + 0.5, Stroke::new(1.0, k.divider));
                }
                if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                    acts.push(Act::Highlight(pr.id.clone()));
                }
                if resp.double_clicked() {
                    acts.push(Act::Edit(pr.clone()));
                }
                let cy = paint_r.center().y;
                let ct = paint_r.top();
                let c = |i: usize| cell(i, ct, ROW_H).translate(vec2(dx, 0.0));
                // #
                let g = w::text(ui, &pr.track_num.to_string(), num(size::BASE, 400), k.text_secondary);
                w::put_center(&pt, &g, pos2(c(0).center().x, cy), k.text_secondary);
                // Date over time.
                if !narrow {
                let gd = w::text(ui, &pr.date_display(), num(size::BASE, 400), k.text_primary);
                let gt = w::text(ui, &pr.time_label, num(size::XS, 400), k.text_tertiary);
                let cx = c(1).center().x;
                if pr.time_label.is_empty() {
                    w::put_center(&pt, &gd, pos2(cx, cy), k.text_primary);
                } else {
                    pt.galley(pos2((cx - gd.size().x / 2.0).round(), (cy - 15.0).round()), gd, k.text_primary);
                    pt.galley(pos2((cx - gt.size().x / 2.0).round(), (cy + 1.5).round()), gt, k.text_tertiary);
                }
                }
                // Shop pill, the same width on every row.
                if !narrow && !pr.shop.trim().is_empty() {
                    let pw = c(2).width() - 16.0;
                    let r = Rect::from_center_size(pos2(c(2).center().x, cy), vec2(pw, 22.0));
                    w::shop_pill_at(ui, &pt, r, pr.shop.trim(), shop_color(&pr.shop));
                    if w::pill_width(ui, pr.shop.trim()) > pw {
                        let tip = ui.interact(r, Id::unique(("wl-pill", &pr.id)), Sense::hover());
                        w::tip(&tip, pr.shop.trim(), None);
                    }
                }
                // Item over its note.
                let ic = c(3);
                // Narrow: the serial leads the line under the item, in bold.
                let sn_lead = narrow && !pr.sn.trim().is_empty();
                let note = if narrow {
                    [pr.shop.trim(), pr.note.trim()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
                } else {
                    crate::format::one_line(pr.note.trim())
                };
                let gdsc = w::trunc(ui, &pr.desc, font(size::BASE, 500), k.text_primary, ic.width() - 16.0);
                let mut cut = gdsc.elided;
                if note.is_empty() && !sn_lead {
                    w::put_left(&pt, &gdsc, ic.left() + 8.0, cy, k.text_primary);
                } else {
                    pt.galley(pos2(ic.left() + 8.0, (cy - 16.0).round()), gdsc, k.text_primary);
                    let mut nx = ic.left() + 8.0;
                    if sn_lead {
                        let gs = w::trunc(ui, pr.sn.trim(), num(size::SM, 600), k.text_primary, ic.width() - 16.0);
                        cut |= gs.elided;
                        nx += gs.size().x + 8.0;
                        pt.galley(pos2(ic.left() + 8.0, (cy + 1.0).round()), gs, k.text_primary);
                    }
                    let room = ic.right() - 8.0 - nx;
                    if !note.is_empty() && room > 24.0 {
                        let gn = w::trunc(ui, &note, font(size::XS, 400), k.text_tertiary, room);
                        cut |= gn.elided || pr.note.trim().contains('\n');
                        pt.galley(pos2(nx, (cy + 1.5).round()), gn, k.text_tertiary);
                    }
                }
                if cut {
                    let it = ui.interact(ic, Id::unique(("wl-item", &pr.id)), Sense::hover());
                    let full = if pr.note.trim().is_empty() { pr.desc.clone() } else { format!("{}\n{}", pr.desc.trim(), pr.note.trim()) };
                    w::tip(&it, &full, None);
                }
                // Serial.
                let sc = c(4);
                if !narrow && !pr.sn.trim().is_empty() {
                    let g = w::trunc(ui, pr.sn.trim(), num(size::MD, 600), k.text_primary, sc.width() - 16.0);
                    w::put_left(&pt, &g, sc.left() + 8.0, cy, k.text_primary);
                    if g.elided {
                        let st = ui.interact(sc, Id::unique(("wl-sn", &pr.id)), Sense::hover());
                        w::tip(&st, pr.sn.trim(), None);
                    }
                }
                // Status toggles: the active one is filled; pressing it again unmarks.
                let st = this.effective_status(pr);
                let sc = c(5);
                let (b1, b2) = (
                    Btn::new("Sold").sm().kind(if st == "sold" { Kind::Tint(k.success) } else { Kind::Ghost }),
                    Btn::new("Returned").sm().kind(if st == "returned" { Kind::Tint(k.danger) } else { Kind::Ghost }),
                );
                // Both as wide as the wider one, for balance.
                let w1 = b1.measure(ui).max(b2.measure(ui));
                let w2 = w1;
                let x0 = sc.center().x - (w1 + 4.0 + w2) / 2.0;
                let r1 = b1.id(("wl-sold", &pr.id)).show_at(ui, Rect::from_min_size(pos2(x0, cy - 13.0), vec2(w1, 26.0)));
                let r2 = b2.id(("wl-ret", &pr.id)).show_at(ui, Rect::from_min_size(pos2(x0 + w1 + 4.0, cy - 13.0), vec2(w2, 26.0)));
                if r1.clicked() {
                    acts.push(Act::Status(pr.clone(), if st == "sold" { "unmarked" } else { "sold" }));
                }
                if r2.clicked() {
                    acts.push(Act::Status(pr.clone(), if st == "returned" { "unmarked" } else { "returned" }));
                }
                // Hover tools.
                let tc = c(6);
                let op = if narrow { 0.0 } else { w::anim(ui, Id::unique(("wl-tools", &pr.id)), hovered || hl, w::T_FAST) * alpha };
                let dr = Rect::from_min_size(pos2(tc.right() - 8.0 - 28.0, cy - 14.0), vec2(28.0, 28.0));
                let er = dr.translate(vec2(-30.0, 0.0));
                let eb = TbBtn::new(Icon::Pencil).size(28.0, 28.0).radius(7.0).icon_size(14.0).show_faded(ui, er, Id::unique(("wl-ed", &pr.id)), op);
                w::tip(&eb, "Edit", Some("Enter"));
                let db = TbBtn::new(Icon::Trash).size(28.0, 28.0).radius(7.0).icon_size(14.0).danger().show_faded(ui, dr, Id::unique(("wl-del", &pr.id)), op);
                w::tip(&db, "Delete", Some("Del"));
                if eb.clicked() {
                    acts.push(Act::Edit(pr.clone()));
                }
                if db.clicked() {
                    acts.push(Act::Delete(pr.clone()));
                }
            }
        });
        self.wl.fresh.retain(|_, t0| now - *t0 < 1.7);
        for a in acts {
            match a {
                Act::Highlight(id) => self.wl.highlighted = Some(id),
                Act::Edit(p) => self.open_product(&ctx, Some(&p)),
                Act::Status(p, st) => {
                    let prev = self.effective_status(&p).to_string();
                    let label = format!("#{}", p.track_num);
                    if matches!((prev.as_str(), st), ("sold", "returned") | ("returned", "sold")) {
                        let title = if st == "sold" { format!("Mark {label} as sold instead of returned?") } else { format!("Mark {label} as returned instead of sold?") };
                        let btn = if st == "sold" { "Mark sold" } else { "Mark returned" };
                        self.ask(&ctx, title, btn, st == "returned", super::ConfirmRun::SwitchStatus { id: p.id.clone(), status: st, prev, label });
                    } else {
                        self.wl_set_status(p.id.clone(), st, prev, label);
                    }
                }
                Act::Delete(p) => {
                    let label = format!("#{}", p.track_num);
                    self.ask(&ctx, format!("Delete {label}?"), "Delete", true, super::ConfirmRun::DeleteProduct { id: p.id.clone(), label });
                }
            }
        }
        self.wl_menus(&ctx);
    }

    pub(super) fn wl_set_status(&mut self, id: String, status: &'static str, prev: String, label: String) {
        self.wl.overrides.insert(id.clone(), status.to_string());
        self.pwrite(PWrite::SetStatus { id: id.clone(), status: status.into() }, PThen::Status { id, status: status.into(), prev, label });
    }

    pub(super) fn wl_delete(&mut self, id: String, label: String) {
        self.wl.hidden.insert(id.clone());
        if self.wl.highlighted.as_deref() == Some(id.as_str()) {
            self.wl.highlighted = None;
        }
        self.pwrite(PWrite::DeleteProduct { id }, PThen::DeleteProduct { label });
    }

    fn wl_menus(&mut self, ctx: &Context) {
        let Some((menu, at, anchor)) = self.wl.menu else { return };
        let k = t();
        match menu {
            WlMenu::Shop => {
                let shops = fake_shops(&self.pm.shops);
                let sel = Selected::Filter(self.wl.shop.as_ref().and_then(|s| shops.iter().find(|x| x.name.eq_ignore_ascii_case(s)).map(|x| x.id)));
                let list = &mut self.wl.shop_list;
                let out = overlay::popover(ctx, Id::unique("pop-wl-shop"), anchor, 260.0, at, |ui| list.show(ui, &shops, sel, false, true, "Search shops", 320.0));
                if let Some(p) = out.inner {
                    self.wl.menu = None;
                    self.wl.shop = match p {
                        Pick::Shop(_, name, _) => Some(name),
                        _ => None,
                    };
                } else if out.dismiss {
                    self.wl.menu = None;
                }
            }
            WlMenu::Status => {
                let cur = self.wl.status;
                let mut picked = None;
                let out = overlay::popover(ctx, Id::unique("pop-wl-status"), anchor, 170.0, at, |ui| {
                    for (i, label) in STATUS.iter().enumerate() {
                        let (r, resp) = w::menu_row(ui, Id::unique(("wl-st", i)), 160.0, false);
                        if cur == i {
                            w::icon(ui.painter(), pos2(r.left() + 8.0 + 7.5, r.center().y), 14.0, Icon::Check, k.text_secondary);
                        }
                        let g = w::text(ui, label, font(size::BASE, 400), k.text_primary);
                        w::put_left(ui.painter(), &g, r.left() + 8.0 + 15.0 + 10.0, r.center().y, k.text_primary);
                        if resp.clicked() {
                            picked = Some(i);
                        }
                    }
                });
                if let Some(i) = picked {
                    self.wl.status = i;
                    self.wl.menu = None;
                } else if out.dismiss {
                    self.wl.menu = None;
                }
            }
        }
    }

    pub(super) fn open_product(&mut self, ctx: &Context, p: Option<&Product>) {
        if self.pm.account.is_none() {
            return;
        }
        let now = crate::portal::shop_now();
        self.wl.ed = match p {
            Some(p) => {
                let when = chrono::NaiveDate::parse_from_str(&p.date_iso, "%Y-%m-%d")
                    .ok()
                    .map(|d| d.and_time(chrono::NaiveTime::parse_from_str(&p.time_label, "%I:%M %p").unwrap_or_default()))
                    .unwrap_or(now);
                Editor {
                    id: Some(p.id.clone()),
                    track: Some(p.track_num),
                    base: p.update_time.clone(),
                    shop: Some(model::canonical_shop(&p.shop)).filter(|s| !s.is_empty()),
                    desc: p.desc.clone(),
                    sn: p.sn.clone(),
                    note: p.note.clone(),
                    when,
                    focus_desc: true,
                    ..Default::default()
                }
            }
            None => Editor { when: now.with_second(0).unwrap_or(now).with_nanosecond(0).unwrap_or(now), focus_list: true, ..Default::default() },
        };
        self.wl.ed.cal_month = self.wl.ed.when.date().with_day(1).unwrap_or(self.wl.ed.when.date());
        self.wl.saving = false;
        // Editing starts from the newest copy.
        if p.is_some() {
            self.portal.send(PCmd::Sync { full: false });
        }
        self.open(ctx, DialogKind::Product);
    }

    pub(super) fn product_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let shops = fake_shops(&self.pm.shops);
        let save = std::cell::Cell::new(false);
        let cancel = std::cell::Cell::new(false);
        let next = self.pm.next_track_num();
        let title = match (&self.wl.ed.id, self.wl.ed.track) {
            (Some(_), Some(n)) => format!("#{n}"),
            _ => format!("Add item #{next}"),
        };
        let saving = self.wl.saving;
        let mut footer = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                let s = Btn::new("Save").kind(Kind::Primary).enabled(!saving).show(ui);
                w::tip(&s, "Save", Some("Enter"));
                if s.clicked() {
                    save.set(true);
                }
                if Btn::new("Cancel").show(ui).clicked() {
                    cancel.set(true);
                }
            });
        };
        let ed = &mut self.wl.ed;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-product"), width: 480.0, phase, confirm: false, body_height: None, icon: None, title: &title },
            None,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 6.0;
                field_label(ui, "Shop");
                if let Some(name) = ed.shop.clone() {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
                    let p = ui.painter();
                    w::fill(p, r, 8.0, k.input_bg);
                    w::ring(p, r, 8.0, 1.0, k.input_border);
                    let pw = w::pill_width(ui, &name).min(width - 40.0);
                    w::shop_pill_at(ui, p, Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - 11.0), vec2(pw, 22.0)), &name, shop_color(&name));
                    w::icon(p, pos2(r.right() - 17.0, r.center().y), 14.0, Icon::ChevronDown, k.text_tertiary);
                    w::tip(&resp, "Change shop", None);
                    if resp.clicked() {
                        ed.shop = None;
                        ed.list = ShopList::new("wl-ed-shops");
                    }
                } else {
                    if std::mem::take(&mut ed.focus_list) {
                        ed.list = ShopList::new("wl-ed-shops");
                    }
                    if let Some(p) = ed.list.show(ui, &shops, Selected::Nothing, true, false, "Search shops", 200.0) {
                        match p {
                            Pick::Shop(_, name, _) | Pick::New(name) => ed.shop = Some(name),
                            Pick::All => {}
                        }
                        ed.focus_desc = true;
                    }
                }
                if ed.shop.is_none() {
                    return;
                }
                let mut enter = false;
                ui.add_space(4.0);
                field_label(ui, "Item");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let id = Id::unique("wl-ed-desc");
                w::take_focus(ui, &mut ed.focus_desc, id);
                let o = Input::new(id, &mut ed.desc).placeholder("Model or description").invalid(ed.missing_desc).show_at(ui, r);
                if o.changed {
                    ed.missing_desc = false;
                }
                enter |= o.enter;
                if ed.missing_desc {
                    field_error(ui, "Write the item first");
                }
                field_label(ui, "Serial");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                enter |= Input::new(Id::unique("wl-ed-sn"), &mut ed.sn).show_at(ui, r).enter;
                // Date and time pickers side by side.
                let half = (width - 12.0) / 2.0;
                let (r, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                let g1 = w::text(ui, "Date", font(size::SM, 500), k.text_secondary);
                ui.painter().galley(r.min, g1, k.text_secondary);
                let g2 = w::text(ui, "Time", font(size::SM, 500), k.text_secondary);
                ui.painter().galley(pos2(r.left() + half + 12.0, r.top()), g2, k.text_secondary);
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let dr = Rect::from_min_size(r.min, vec2(half, 30.0));
                let tr = Rect::from_min_max(pos2(r.left() + half + 12.0, r.top()), r.max);
                let now = ui.input(|i| i.time);
                let date_open = ed.picker.is_some_and(|p| p.0);
                let time_open = ed.picker.is_some_and(|p| !p.0);
                let dresp = datetime::field(ui, Id::unique("wl-ed-date"), dr, Icon::Calendar, &datetime::date_label(ed.when.date()), date_open);
                w::tip(&dresp, "Date", None);
                if dresp.clicked() {
                    ed.picker = if date_open { None } else { Some((true, now, dr)) };
                    ed.cal_month = ed.when.date().with_day(1).unwrap_or(ed.when.date());
                }
                if let Some(d) = ed.shots_picker.take() {
                    ed.picker = Some((d, now, if d { dr } else { tr }));
                }
                let tresp = datetime::field(ui, Id::unique("wl-ed-time"), tr, Icon::Clock, &datetime::time_label(ed.when.time()), time_open);
                w::tip(&tresp, "Time", None);
                if tresp.clicked() {
                    ed.picker = if time_open { None } else { Some((false, now, tr)) };
                }
                field_label(ui, "Note");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                enter |= Input::new(Id::unique("wl-ed-note"), &mut ed.note).show_at(ui, r).enter;
                if enter {
                    save.set(true);
                }
            },
            Some(&mut footer),
        );
        // The open picker, above the dialog.
        if let Some((is_date, at, anchor)) = self.wl.ed.picker {
            let today = crate::portal::shop_now().date();
            let ed = &mut self.wl.ed;
            if is_date {
                let (sel, mut month) = (ed.when.date(), ed.cal_month);
                let pop = overlay::popover(ctx, Id::unique("pop-wl-date"), anchor, 7.0 * 34.0 + 10.0, at, |ui| datetime::calendar(ui, Id::unique("wl-cal"), &mut month, sel, today));
                ed.cal_month = month;
                if let Some(d) = pop.inner {
                    ed.when = d.and_time(ed.when.time());
                    ed.picker = None;
                } else if pop.dismiss {
                    ed.picker = None;
                }
            } else {
                let first = ctx.input(|i| i.time) - at < 0.05;
                let cur = ed.when.time();
                let pop = overlay::popover(ctx, Id::unique("pop-wl-time"), anchor, 3.0 * 56.0 + 8.0 + 10.0, at, |ui| datetime::clock(ui, Id::unique("wl-clock"), cur, first));
                if let Some(t) = pop.inner {
                    ed.when = ed.when.date().and_time(t);
                } else if pop.dismiss {
                    ed.picker = None;
                }
            }
        }
        if save.get() && !self.wl.saving && self.wl.ed.picker.is_none() {
            self.save_product();
        }
        out.close || cancel.get()
    }

    fn save_product(&mut self) {
        let ed = &mut self.wl.ed;
        let Some(shop) = ed.shop.clone() else { return };
        ed.missing_desc = ed.desc.trim().is_empty();
        if ed.missing_desc {
            ed.focus_desc = true;
            return;
        }
        let when = ed.when.format("%Y-%m-%dT%H:%M").to_string();
        let (desc, sn, note) = (ed.desc.trim().to_string(), ed.sn.trim().to_string(), ed.note.trim().to_string());
        let (w, edit) = match ed.id.clone() {
            Some(id) => (PWrite::UpdateProduct { id, base: ed.base.clone(), shop, desc, sn, note, when }, true),
            None => (PWrite::CreateProduct { id: crate::portal::auto_id(), track_num: None, shop, desc, sn, note, when }, false),
        };
        self.wl.saving = true;
        self.wl.last_write = Some(w.clone());
        self.pwrite(w, PThen::SaveProduct { edit });
    }
}

/// The row tint for a status: green for sold, red for returned, none for unmarked.
fn status_tint(status: &str) -> Option<egui::Color32> {
    let k = t();
    let a = if super::theme::dark() { 0.13 } else { 0.08 };
    match status {
        "sold" => Some(super::theme::fade(k.success, a)),
        "returned" => Some(super::theme::fade(k.danger, a)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_colours_follow_the_alias() {
        assert_eq!(shop_color("Liron"), shop_color("liton"));
    }
}
