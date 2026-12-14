//! The main table (Table.tsx): virtualized 46 px rows, only the visible ones are built.

use egui::{pos2, vec2, Id, Rect, Sense, Stroke, Ui};

use super::icons::Icon;
use super::theme::{self, bangla, fade, font, num, size, t};
use super::widgets::{self as w, Btn, Check, Kind, TbBtn};
use super::App;

const ROW_H: f32 = 54.0;
/// Room between neighbouring row cards (top and bottom of each row slot).
const CARD_GAP: f32 = 5.0;
const HEAD_H: f32 = 32.0;
const MAX_CHIPS: usize = 4;

/// Column x ranges (left, right) for a content width.
struct Cols {
    x: [f32; 8],
    narrow: bool,
}

impl Cols {
    fn new(left: f32, width: f32, narrow: bool) -> Cols {
        let fixed: [f32; 7] = if narrow { [24.0, 0.0, 0.0, 76.0, 96.0, 0.0, 68.0] } else { [28.0, 34.0, 96.0, 104.0, 148.0, 0.0, 176.0] };
        let mut wd = fixed;
        let rest = width - fixed.iter().sum::<f32>();
        if narrow && rest < 0.0 {
            // minmax(0, 96px): the Shop column gives way first.
            wd[4] = (96.0 + rest).max(0.0);
        }
        wd[5] = rest.max(0.0);
        let mut x = [left; 8];
        for i in 0..7 {
            x[i + 1] = x[i] + wd[i];
        }
        Cols { x, narrow }
    }
    fn cell(&self, i: usize, top: f32, h: f32) -> Rect {
        Rect::from_min_max(pos2(self.x[i], top), pos2(self.x[i + 1], top + h))
    }
}

/// One row's chip layout: (chip rects, "+N" rect).
fn chip_layout(ui: &Ui, texts: &[String], area: Rect, max_chips: usize, narrow: bool) -> (Vec<Rect>, Option<(Rect, usize)>) {
    let n = texts.len();
    let shown = n.min(max_chips);
    let more = n.saturating_sub(max_chips);
    let f = font(size::SM, 400);
    let mut right = area.right();
    let mut more_rect = None;
    if more > 0 && !narrow {
        let label = format!("+{more}");
        let mw = (w::galley_w(ui, &label, num(size::SM, 400)) + 16.0).ceil();
        // The "+N" button follows the chips; place it after laying them out.
        right -= mw + 6.0;
        more_rect = Some((mw, more));
    }
    let avail = (right - area.left()).max(0.0);
    let gaps = 6.0 * shown.saturating_sub(1) as f32;
    let single = n == 1;
    let mut base: Vec<f32> = texts[..shown]
        .iter()
        .map(|s| {
            let natural = w::galley_w(ui, s, f.clone()) + 20.0;
            if single {
                natural.max(72.0).min(avail)
            } else if narrow {
                natural.max(0.0)
            } else {
                natural.clamp(72.0, 240.0)
            }
        })
        .collect();
    // flex: 0 1 auto: shrink in proportion to size, down to min-width (72, or 0 when narrow).
    let min = if narrow { 0.0 } else { 72.0 };
    let room = avail - gaps;
    if narrow && shown > 0 {
        // chip-note { flex: 1 1 auto }: grow to fill too.
        let total: f32 = base.iter().sum();
        if total < room {
            let extra = (room - total) / shown as f32;
            for b in &mut base {
                *b += extra;
            }
        }
    }
    for _ in 0..4 {
        let total: f32 = base.iter().sum();
        if total <= room + 0.5 {
            break;
        }
        let excess = total - room;
        let shrinkable: f32 = base.iter().filter(|b| **b > min).sum();
        if shrinkable <= 0.0 {
            break;
        }
        for b in &mut base {
            if *b > min {
                *b = (*b - excess * *b / shrinkable).max(min);
            }
        }
    }
    let cy = area.center().y;
    let mut x = area.left();
    let mut rects = Vec::with_capacity(shown);
    for b in base {
        rects.push(Rect::from_min_size(pos2(x, cy - 13.0), vec2(b.max(0.0), 26.0)));
        x += b + 6.0;
    }
    let more = more_rect.map(|(mw, m)| (Rect::from_min_size(pos2(x, cy - 13.0), vec2(mw, 26.0)), m));
    (rects, more)
}

impl App {
    pub(super) fn table(&mut self, ui: &mut Ui, panel: Rect) {
        let ctx = ui.ctx().clone();
        let k = t();
        let narrow = panel.width() + 16.0 < 760.0;
        let cols = Cols::new(panel.left() + 12.0, panel.width() - 24.0, narrow);
        let notes_w = cols.x[6] - cols.x[5];
        let max_chips = (((notes_w - 40.0) / 120.0).floor() as isize).clamp(1, MAX_CHIPS as isize) as usize;
        let max_chips = if narrow { max_chips.max(1) } else { max_chips };
        let now = ctx.input(|i| i.time);

        // ── Header ──
        let head = Rect::from_min_max(panel.min, pos2(panel.right(), panel.top() + HEAD_H));
        let p = ui.painter().clone();
        p.hline(head.left()..=head.right(), head.bottom() - 0.5, Stroke::new(1.0, k.divider));
        let all = !self.view.is_empty() && self.view.iter().all(|r| self.checked.contains(&r.ev.id));
        let some = !all && self.view.iter().any(|r| self.checked.contains(&r.ev.id));
        // The header checkbox carries `.chk .checkbox { opacity: 0 }` with no rule to show it, so
        // it's invisible but clickable, exactly like the web build.
        let st = if all { Check::On } else if some { Check::Mixed } else { Check::Off };
        let hc = w::checkbox(ui, cols.cell(0, head.top(), HEAD_H), Id::unique("select-all"), st, 0.0);
        hc.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, matches!(st, Check::On), "Select all"));
        let hc = ui.interact(hc.rect, Id::unique("select-all-hit"), Sense::click());
        if hc.clicked() {
            if all {
                self.checked.clear();
            } else {
                self.checked = self.view.iter().map(|r| r.ev.id).collect();
            }
        }
        let hf = font(size::XS, 600);
        let hy = head.center().y;
        let th = |i: usize, s: &str, center: bool| {
            let c = cols.cell(i, head.top(), HEAD_H);
            if c.width() <= 0.0 {
                return;
            }
            let g = w::text(ui, s, hf.clone(), k.text_tertiary);
            if center {
                w::put_center(&p, &g, pos2(c.center().x, hy), k.text_tertiary);
            } else {
                w::put_left(&p, &g, c.left() + 8.0, hy, k.text_tertiary);
            }
        };
        if !narrow {
            th(1, "#", true);
            th(2, "Day", true);
        }
        th(3, "Date & time", true);
        th(4, "Shop", true);
        th(5, "Notes", false);

        // ── Body ──
        let body = Rect::from_min_max(pos2(panel.left(), head.bottom()), panel.max);
        let n = self.view.len();
        let has_sel = !self.checked.is_empty();
        let scroll_to = if std::mem::take(&mut self.scroll_to_highlight) { self.highlighted.and_then(|h| self.pos.get(&h).copied()) } else { None };
        let view = self.view.clone();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("table-body"));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let mut acts: Vec<RowAct> = Vec::new();
        let since = self.page_since;
        let reduce = w::reduce_motion();
        egui::ScrollArea::vertical().id_salt("table").auto_shrink([false, false]).show_viewport(&mut child, |ui, vp| {
            let total = 4.0 + n as f32 * ROW_H + super::fab::CLEARANCE;
            ui.set_height(total);
            ui.set_width(body.width());
            let origin = ui.max_rect().min;
            if let Some(i) = scroll_to {
                let r = Rect::from_min_size(pos2(origin.x, origin.y + 4.0 + i as f32 * ROW_H), vec2(body.width(), ROW_H));
                ui.scroll_to_rect(r, None);
            }
            // Visible range plus a little overscan.
            let first = (((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize).saturating_sub(2);
            let last = (((vp.bottom() - 4.0) / ROW_H).ceil().max(0.0) as usize + 2).min(n);
            let x_shift = origin.x - body.left();
            let first_visible = ((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize;
            let cols = Cols::new(cols.x[0] + x_shift, cols.x[7] - cols.x[0], narrow);
            // Pointer row (for hover tints and the dividers next to it).
            let hover_i = ui.input(|i| i.pointer.hover_pos()).filter(|p| ui.clip_rect().contains(*p) && ui.ctx().layer_id_at(*p) == Some(ui.layer_id())).and_then(|p| {
                let y = p.y - origin.y - 4.0;
                let x_ok = p.x >= origin.x + 8.0 && p.x <= origin.x + body.width() - 8.0;
                (y >= 0.0 && x_ok).then(|| (y / ROW_H) as usize).filter(|&i| i < n)
            });
            for (i, row) in view.iter().enumerate().take(last).skip(first) {
                let id = row.ev.id;
                let top = origin.y + 4.0 + i as f32 * ROW_H;
                let rr = Rect::from_min_max(pos2(origin.x + 8.0, top), pos2(origin.x + body.width() - 8.0, top + ROW_H));
                let hl = self.highlighted == Some(id);
                let ck = self.checked.contains(&id);
                let hovered = hover_i == Some(i);
                // New rows slide down 6 px and fade in; an accent wash fades over 1.6 s.
                let (mut alpha, mut dy, mut flash) = (1.0, 0.0, 0.0);
                // Entrance cascade after switching to the page.
                if !reduce {
                    let j = i.saturating_sub(first_visible).min(14) as f64;
                    // The same arrival as the Price list's List | Grid switch.
                    let tt = ((now - since - j * 0.035) / 0.5).clamp(0.0, 1.0) as f32;
                    if tt < 1.0 {
                        ui.ctx().request_repaint();
                        alpha = w::smoothstep(0.0, 0.85, tt);
                        dy = 10.0 * (1.0 - w::ease_out(tt));
                    }
                }
                if let Some(&t0) = self.fresh.get(&id) {
                    let a = (now - t0) as f32;
                    let e = w::ease_out((a / 0.32).clamp(0.0, 1.0));
                    alpha = e;
                    dy = -6.0 * (1.0 - e);
                    flash = 1.0 - w::ease_out((a / 1.6).clamp(0.0, 1.0));
                    if a < 1.6 {
                        ui.ctx().request_repaint();
                    }
                }
                let rr_paint = rr.translate(vec2(0.0, dy));
                let row_resp = ui.interact(rr, Id::unique(("row", id)), Sense::click());
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(alpha);
                // The row's card: raised, lifting under the pointer, sunk while picked.
                let card = rr_paint.shrink2(vec2(2.0, CARD_GAP));
                let hv = w::anim(ui, Id::unique(("rowh", id)), hovered, w::T_FAST);
                let sunk = w::anim(ui, Id::unique(("rows", id)), hl || ck, w::T_BASE);
                w::neu_row(&painter, card, if row.done() { 0.55 } else { 1.0 }, hv, sunk);
                if ck {
                    w::fill(&painter, card, 12.0, k.accent_a(0.07));
                }
                if hl {
                    w::ring(&painter, card, 12.0, 1.0, k.state_selected_border);
                }
                if flash > 0.0 {
                    w::fill(&painter, card, 12.0, k.accent_a(0.14 * flash));
                }
                if row_resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                    acts.push(RowAct::Highlight(id));
                }
                if row_resp.double_clicked() {
                    acts.push(RowAct::Open(id, None));
                }
                let cy = rr_paint.center().y;
                let ct = rr_paint.top();
                let done = row.done();
                let mut dim = painter.clone();
                if done {
                    dim.multiply_opacity(0.55);
                }

                // Checkbox: shown on hover, when ticked, or while anything is ticked.
                let cb_vis = w::anim(ui, Id::unique(("cbv", id)), hovered || ck || has_sel, w::T_FAST);
                let cb = w::checkbox(ui, cols.cell(0, ct, ROW_H), Id::unique(("cb", id)), if ck { Check::On } else { Check::Off }, cb_vis * alpha);
                cb.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, ck, format!("Select #{}", i + 1)));
                if cb.clicked() {
                    acts.push(RowAct::Toggle(id));
                }
                if !cols.narrow {
                    let g = w::text(ui, &(i + 1).to_string(), num(size::BASE, 400), k.text_secondary);
                    w::put_center(&painter, &g, pos2(cols.cell(1, ct, ROW_H).center().x, cy), k.text_secondary);
                    let g = w::text(ui, row.day, bangla(size::MD), k.text_secondary);
                    w::put_center(&dim, &g, pos2(cols.cell(2, ct, ROW_H).center().x, cy), k.text_secondary);
                }
                // Date & time.
                let wc = cols.cell(3, ct, ROW_H);
                // `.when` is nowrap and not clipped: the text may run past the cell.
                let gd = w::text(ui, &row.date, num(size::BASE, 400), k.text_primary);
                let gt = w::text(ui, &row.time, num(size::XS, 400), k.text_tertiary);
                let (l1, l2) = (16.25, 13.75);
                let y0 = cy - (l1 + l2) / 2.0;
                let cx = wc.center().x;
                dim.galley(pos2((cx - gd.size().x / 2.0).round(), (y0 + (l1 - gd.size().y) / 2.0).round()), gd, k.text_primary);
                dim.galley(pos2((cx - gt.size().x / 2.0).round(), (y0 + l1 + (l2 - gt.size().y) / 2.0).round()), gt, k.text_tertiary);
                // Shop pill (128 wide; the whole cell when narrow).
                let sc = cols.cell(4, ct, ROW_H);
                if sc.width() > 16.0 {
                    let pw = if cols.narrow { sc.width() - 16.0 } else { 128.0 };
                    let pr = Rect::from_center_size(pos2(sc.center().x, cy), vec2(pw, 22.0));
                    w::shop_pill_neu(ui, &dim, pr, &row.ev.shop_name, w::shop_color(&row.ev.shop_color));
                    let pt = ui.interact(pr, Id::unique(("pill", id)), Sense::click());
                    w::tip(&pt, &row.ev.shop_name, None);
                    if pt.secondary_clicked() {
                        acts.push(RowAct::ShopMenu(row.ev.shop_id, pr));
                    } else if pt.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                        acts.push(RowAct::Highlight(id));
                    }
                    if pt.double_clicked() {
                        acts.push(RowAct::Open(id, None));
                    }
                }
                // Notes chips.
                let nc = cols.cell(5, ct, ROW_H);
                let area = Rect::from_min_max(pos2(nc.left() + 8.0, nc.top()), pos2(nc.right() - 8.0, nc.bottom()));
                let (chips, more) = chip_layout(ui, &row.chips, area, max_chips, cols.narrow);
                let chip_op = if done { if hovered || hl { 0.8 } else { 0.55 } } else { 1.0 };
                let mut cp = painter.clone();
                cp.multiply_opacity(chip_op);
                cp.set_clip_rect(area.intersect(ui.clip_rect()));
                for (ci, cr) in chips.iter().enumerate() {
                    let cid = Id::unique(("chip", id, ci));
                    let resp = ui.interact(cr.intersect(area), cid, Sense::click());
                    let h = w::anim(ui, cid.with("h"), resp.contains_pointer(), w::T_FAST);
                    // A hollow pressed into the card; it rises a little under the pointer.
                    let (nb, ..) = super::paint::neu_colors();
                    w::fill(&cp, *cr, 9.0, nb);
                    super::paint::neu_hollow(&cp, *cr, 9.0, 4.0, 1.0 - 0.45 * h);
                    let g = w::trunc(ui, &row.chips[ci], font(size::SM, 400), k.text_primary, cr.width() - 20.0);
                    w::put_left(&cp, &g, cr.left() + 10.0, cy, k.text_primary);
                    let full = row.entries.get(ci).map(|e| e.text.as_str()).unwrap_or("");
                    // The × that deletes this update, revealed on hover.
                    let xr = Rect::from_center_size(pos2(cr.right() - 2.0 - 10.0, cy), vec2(20.0, 20.0));
                    let xresp = ui.interact(xr.intersect(area), cid.with("x"), if h > 0.01 { Sense::click() } else { Sense::hover() });
                    if h > 0.0 {
                        let mut xp = cp.clone();
                        xp.multiply_opacity(h);
                        let xh = w::anim(ui, cid.with("xh"), xresp.hovered(), w::T_FAST);
                        w::fill(&xp, xr, 5.0, k.surface_raised);
                        w::icon(&xp, xr.center(), 11.0, Icon::X, theme::lerp(k.text_tertiary, k.danger, xh));
                    }
                    if xresp.hovered() && h > 0.01 {
                        w::tip(&xresp, "Delete update", None);
                    } else {
                        w::tip(&resp, full, None);
                    }
                    // Tauri's row check looks for `.chip`, but chips are `.chip-note`, so a
                    // press on a chip (not its × button) highlights the row as well.
                    if resp.hovered() && !(xresp.hovered() && h > 0.01) && ui.input(|i| i.pointer.primary_pressed()) {
                        acts.push(RowAct::Highlight(id));
                    }
                    if xresp.clicked() && h > 0.01 {
                        acts.push(RowAct::DeleteEntry(id, ci));
                    } else if resp.double_clicked() {
                        acts.push(RowAct::Open(id, Some(ci)));
                    } else if resp.clicked() {
                        acts.push(RowAct::ChipClick(id, ci));
                    }
                }
                if let Some((mr, m)) = more {
                    let mid = Id::unique(("more", id));
                    let resp = ui.interact(mr, mid, Sense::click());
                    let h = w::anim(ui, mid.with("h"), resp.hovered(), w::T_FAST);
                    w::fill(&cp, mr, 7.0, fade(k.state_hover, h));
                    let c = theme::lerp(k.text_secondary, k.text_primary, h);
                    let g = w::text(ui, &format!("+{m}"), num(size::SM, 400), c);
                    w::put_center(&cp, &g, mr.center(), c);
                    if resp.clicked() {
                        acts.push(RowAct::Open(id, None));
                    }
                }
                // Buttons, right-aligned.
                let bc = cols.cell(6, ct, ROW_H);
                let mut x = bc.right() - 8.0;
                // Narrow: 34 + 2 + 28 px don't fit the 52 px content box, so flexbox
                // shrinks both buttons in proportion to their widths.
                let (bw, trash_w) = if cols.narrow {
                    let k = ((bc.width() - 16.0 - 2.0) / (34.0 + 28.0)).min(1.0);
                    (34.0 * k, 28.0 * k)
                } else {
                    (86.0, 30.0)
                };
                let tr = Rect::from_min_size(pos2(x - trash_w, cy - 15.0), vec2(trash_w, 30.0));
                let trash = TbBtn::new(Icon::Trash).size(trash_w, 30.0).color(k.text_tertiary).danger().show_faded(ui, tr, Id::unique(("del", id)), alpha);
                w::tip(&trash, "Delete", Some("Del"));
                if trash.clicked() {
                    acts.push(RowAct::Delete(id));
                }
                x = tr.left() - 2.0;
                let br = Rect::from_min_size(pos2(x - bw, cy - 13.0), vec2(bw, 26.0));
                let label = if cols.narrow { "" } else if done { "Reopen" } else { "Done" };
                let b = if done { Btn::new(label).icon(Icon::Undo, 14.0) } else { Btn::new(label).icon(Icon::Check, 14.0).kind(Kind::Done) }.neu();
                let was = ui.opacity();
                ui.multiply_opacity(alpha);
                let resp = b.sm().width(bw).id(("st", id)).show_at(ui, br);
                ui.set_opacity(was);
                if !done {
                    w::tip(&resp, "Mark resolved", Some("Enter"));
                }
                if resp.clicked() {
                    acts.push(if done { RowAct::Reopen(id) } else { RowAct::Resolve(id) });
                }
                x = br.left() - 2.0;
                if !cols.narrow {
                    let ar = Rect::from_min_size(pos2(x - 30.0, cy - 15.0), vec2(30.0, 30.0));
                    let add = TbBtn::new(Icon::Plus).size(30.0, 30.0).color(k.text_tertiary).show_faded(ui, ar, Id::unique(("add", id)), alpha);
                    w::tip(&add, "Add update", None);
                    if add.clicked() {
                        acts.push(RowAct::Add(id));
                    }
                }
            }
        });
        for a in acts {
            self.row_act(&ctx, a, now);
        }
        // A second press right after a chip click: open that update for editing.
        if let Some((id, ci, t0)) = self.chip_click {
            if now - t0 > 0.4 {
                self.chip_click = None;
            } else if ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) && self.dialog_open(super::DialogKind::Entry) {
                self.chip_click = None;
                if self.entry.id == id && self.entry.editing.is_none() {
                    if let Some(e) = self.model.row(id).and_then(|r| r.entries.get(ci).cloned()) {
                        self.entry.editing = Some(ci);
                        self.entry.draft = e.text;
                        self.entry.focus_edit = true;
                    }
                }
            }
        }
        self.fresh.retain(|_, t0| now - *t0 < 1.7);
    }

    fn row_act(&mut self, ctx: &egui::Context, a: RowAct, now: f64) {
        match a {
            RowAct::Highlight(id) => {
                self.highlight(Some(id));
                ctx.memory_mut(|m| {
                    if let Some(f) = m.focused() {
                        m.surrender_focus(f);
                    }
                });
            }
            RowAct::Open(id, edit) => self.open_entry(ctx, id, edit, false),
            RowAct::ShopMenu(shop, at) => {
                self.menu = Some((super::Menu::Pill(shop), now));
                self.menu_anchor = at;
            }
            RowAct::ChipClick(id, ci) => {
                self.chip_click = Some((id, ci, now));
                self.open_entry(ctx, id, None, false);
            }
            RowAct::Toggle(id) => {
                if !self.checked.remove(&id) {
                    self.checked.insert(id);
                }
            }
            RowAct::DeleteEntry(id, ci) => self.run(crate::worker::Op::DeleteEntry { id, index: ci }, super::Then::DeleteEntry { index: ci }),
            RowAct::Delete(id) => self.ask_delete(ctx, vec![id]),
            RowAct::Resolve(id) => self.resolve(id),
            RowAct::Reopen(id) => self.reopen(id),
            RowAct::Add(id) => self.open_entry(ctx, id, None, true),
        }
    }
}

enum RowAct {
    Highlight(i64),
    /// Right-click on a shop badge: the shop and the badge's rect.
    ShopMenu(i64, Rect),
    Open(i64, Option<usize>),
    ChipClick(i64, usize),
    Toggle(i64),
    DeleteEntry(i64, usize),
    Delete(i64),
    Resolve(i64),
    Reopen(i64),
    Add(i64),
}
