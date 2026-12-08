//! What both portal pages share: replies from the portal thread, undo, the refresh button,
//! the "not signed in" state, and the two glass sheets (same-day sale, changed on the web).

use egui::{pos2, vec2, Align, Context, Id, Layout, Rect, Sense, Ui};

use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase, ToastAction, ToastKind, ToastOpts};
use super::theme::{self, font, num, size, t};
use super::widgets::{self as w, Btn, Kind, TbBtn};
use super::{App, DialogKind};
use crate::portal::fs::Doc;
use crate::portal::{PCmd, PMsg, PWrite, Sale, WriteErr, WriteOk};

/// What to do when a portal reply comes back.
pub enum PThen {
    /// The same-day check before a new sale.
    CheckDay,
    SaveSale { id: String, edit: Option<Sale> },
    SaveProduct { edit: bool },
    Status { id: String, status: String, prev: String, label: String },
    DeleteProduct { label: String },
    SavePrice { id: String, before: Option<crate::portal::PriceItem>, label: String },
    SetPrice { id: String, prev: i64, price: i64, label: String },
    DeletePrice { label: String },
    /// A brand / type list change: the toast, and how to undo it.
    Catalog { title: String, undo: Option<PWrite> },
    Undo,
}

pub struct ConflictUi {
    pub mine: PWrite,
    pub theirs: Doc,
}

pub struct SameDayUi {
    pub date: String,
    pub existing: Vec<Sale>,
}

/// 12500 → "12,500"; 12.5 → "12.5".
pub fn money(v: f64) -> String {
    let neg = v < 0.0;
    let r = (v.abs() * 100.0).round() / 100.0;
    let whole = r.trunc() as i64;
    let frac = ((r - r.trunc()) * 100.0).round() as i64;
    let digits = whole.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if frac > 0 {
        let f = format!("{frac:02}");
        out.push('.');
        out.push_str(f.trim_end_matches('0'));
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

/// "just now", "3 min ago", "2 h ago", "4 days ago".
pub fn ago(millis: i64) -> String {
    let s = ((crate::portal::now_millis() - millis) / 1000).max(0);
    match s {
        0..=44 => "just now".into(),
        45..=3599 => format!("{} min ago", (s + 30) / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

impl App {
    pub(super) fn ptag(&mut self, then: PThen) -> u64 {
        let tag = self.next_tag;
        self.next_tag += 1;
        self.p_pending.insert(tag, then);
        tag
    }

    pub(super) fn pwrite(&mut self, w: PWrite, then: PThen) {
        let tag = self.ptag(then);
        self.portal.send(PCmd::Write { tag, w });
    }

    pub(super) fn portal_undo(&mut self, w: PWrite) {
        self.pwrite(w, PThen::Undo);
    }

    pub(super) fn on_portal(&mut self, ctx: &Context, m: PMsg) {
        match m {
            PMsg::Model(m) => {
                // Optimistic status changes stay until the model agrees (or a write fails).
                self.wl.overrides.retain(|id, st| m.products.iter().any(|p| &p.id == id && &p.status != st));
                self.wl.hidden.retain(|id| m.products.iter().any(|p| &p.id == id));
                self.pl.overrides.retain(|id, v| m.prices.iter().any(|p| &p.id == id && p.price != *v));
                self.pl.hidden.retain(|id| m.prices.iter().any(|p| &p.id == id));
                self.pm = m;
            }
            PMsg::Notice(s) => self.toast(ctx, s, ToastOpts { ms: Some(8000), ..Default::default() }),
            PMsg::Day { tag, date, existing } => {
                if !matches!(self.p_pending.remove(&tag), Some(PThen::CheckDay)) {
                    return;
                }
                if existing.is_empty() {
                    self.send_new_sale(date);
                } else {
                    self.sale.saving = false;
                    self.same_day = Some(SameDayUi { date, existing });
                    self.open(ctx, DialogKind::SameDay);
                }
            }
            PMsg::Done { tag, result } => {
                let Some(then) = self.p_pending.remove(&tag) else { return };
                match result {
                    Ok(ok) => self.portal_ok(ctx, then, ok),
                    Err(e) => self.portal_err(ctx, then, e),
                }
            }
        }
    }

    fn portal_ok(&mut self, ctx: &Context, then: PThen, ok: WriteOk) {
        // Honest about where it went: queued writes haven't reached the database yet.
        let offline = ok.queued.then(|| "Not sent yet: no connection. Sends when back online.".to_string());
        match then {
            PThen::CheckDay => {}
            PThen::SaveSale { id, edit } => {
                self.sale.saving = false;
                self.sale.celebrate(ctx);
                let undo = match &edit {
                    None => PWrite::DeleteSale { id },
                    Some(b) => PWrite::UpdateSale { id, base: String::new(), date: b.date.clone(), sale: b.sale, cost: b.cost, profit: b.profit },
                };
                let title = if edit.is_some() { "Sale updated" } else { "Sale saved" };
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, body: offline, action: Some(("Undo".into(), ToastAction::Portal(undo))), ..Default::default() });
            }
            PThen::SaveProduct { edit } => {
                self.wl.saving = false;
                if self.dialog_open(DialogKind::Product) {
                    self.close_dialog(ctx);
                }
                let n = ok.track_num.map(|n| format!("#{n} ")).unwrap_or_default();
                let title = if edit { format!("{n}saved").trim().to_string() } else { format!("{n}added").trim().to_string() };
                let title = capitalize_first(&title);
                if !edit {
                    self.wl.fresh.insert(ok.id.clone(), ctx.input(|i| i.time));
                }
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, body: offline, ..Default::default() });
            }
            PThen::Status { id, status, prev, label } => {
                let (title, kind) = match status.as_str() {
                    "sold" => (format!("{label} marked as sold"), ToastKind::Success),
                    "returned" => (format!("{label} marked as returned"), ToastKind::Info),
                    _ => (format!("{label} unmarked"), ToastKind::Info),
                };
                self.toast(ctx, title, ToastOpts { kind, body: offline, action: Some(("Undo".into(), ToastAction::Portal(PWrite::SetStatus { id, status: prev }))), ..Default::default() });
            }
            PThen::DeleteProduct { label } => {
                let action = ok.before.map(|fields| ("Undo".to_string(), ToastAction::Portal(PWrite::Restore { coll: crate::portal::PRODUCTS.into(), id: ok.id.clone(), fields })));
                self.toast(ctx, format!("{label} deleted"), ToastOpts { kind: ToastKind::Delete, body: offline, action, ..Default::default() });
            }
            PThen::SavePrice { id, before, label } => {
                self.pl.saving = false;
                if self.dialog_open(DialogKind::Price) {
                    self.close_dialog(ctx);
                }
                let undo = match &before {
                    None => PWrite::DeletePrice { id: id.clone() },
                    Some(b) => PWrite::UpdatePrice { id: id.clone(), base: String::new(), brand: b.brand.clone(), typ: b.typ.clone(), model: b.model.clone(), price: b.price, notes: b.notes.clone() },
                };
                if before.is_none() {
                    self.pl.fresh.insert(id, ctx.input(|i| i.time));
                }
                let title = if before.is_some() { format!("{label} saved") } else { format!("{label} added") };
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, body: offline, action: Some(("Undo".into(), ToastAction::Portal(undo))), ..Default::default() });
            }
            PThen::SetPrice { id, prev, price, label } => {
                let title = format!("{label}: {} → {}", money(prev as f64), money(price as f64));
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, body: offline, action: Some(("Undo".into(), ToastAction::Portal(PWrite::SetPrice { id, price: prev }))), ..Default::default() });
            }
            PThen::DeletePrice { label } => {
                let action = ok.before.map(|fields| ("Undo".to_string(), ToastAction::Portal(PWrite::Restore { coll: crate::portal::PRICES.into(), id: ok.id.clone(), fields })));
                self.toast(ctx, format!("{label} deleted"), ToastOpts { kind: ToastKind::Delete, body: offline, action, ..Default::default() });
            }
            PThen::Catalog { title, undo } => {
                let action = undo.map(|u| ("Undo".to_string(), ToastAction::Portal(u)));
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, body: offline, action, ..Default::default() });
            }
            PThen::Undo => {
                if ok.queued {
                    self.toast(ctx, "Undone here", ToastOpts { body: offline, ..Default::default() });
                }
            }
        }
    }

    fn portal_err(&mut self, ctx: &Context, then: PThen, e: WriteErr) {
        self.sale.saving = false;
        self.wl.saving = false;
        self.pl.saving = false;
        match (&then, e) {
            (PThen::SetPrice { id, label, .. }, e) => {
                self.pl.overrides.remove(id);
                let msg = match e {
                    WriteErr::Deleted => "It was deleted on the web".to_string(),
                    WriteErr::Conflict(_) => "It changed on the web".to_string(),
                    WriteErr::Failed(m) => m,
                };
                self.error(ctx, &format!("Couldn't change the price of {label}"), &msg);
            }
            (PThen::DeletePrice { label }, e) => {
                self.pl.hidden.clear();
                let msg = match e {
                    WriteErr::Deleted => format!("{label} was already deleted on the web"),
                    WriteErr::Conflict(_) => "It changed on the web".to_string(),
                    WriteErr::Failed(m) => m,
                };
                self.error(ctx, &format!("Couldn't delete {label}"), &msg);
            }
            (PThen::Catalog { .. }, e) => {
                let msg = match e {
                    WriteErr::Deleted | WriteErr::Conflict(_) => "A price changed on the web meanwhile. Synced; try again.".to_string(),
                    WriteErr::Failed(m) => m,
                };
                self.portal.send(PCmd::Sync { full: false });
                self.error(ctx, "Couldn't save the list", &msg);
            }
            (PThen::Status { id, .. }, e) => {
                self.wl.overrides.remove(id);
                let msg = match e {
                    WriteErr::Deleted => "It was deleted on the web".to_string(),
                    WriteErr::Conflict(_) => "It changed on the web".to_string(),
                    WriteErr::Failed(m) => m,
                };
                let label = match &then {
                    PThen::Status { label, .. } => label.clone(),
                    _ => String::new(),
                };
                self.error(ctx, &format!("Couldn't change {label}"), &msg);
            }
            (PThen::DeleteProduct { label }, e) => {
                self.wl.hidden.clear();
                let msg = match e {
                    WriteErr::Deleted => format!("{label} was already deleted on the web"),
                    WriteErr::Conflict(_) => "It changed on the web".to_string(),
                    WriteErr::Failed(m) => m,
                };
                self.error(ctx, &format!("Couldn't delete {label}"), &msg);
            }
            (PThen::Undo, e) => {
                let msg = match e {
                    WriteErr::Deleted => "It was deleted on the web".to_string(),
                    WriteErr::Conflict(_) => "It changed on the web".to_string(),
                    WriteErr::Failed(m) => m,
                };
                self.error(ctx, "Couldn't undo", &msg);
            }
            (_, WriteErr::Deleted) => {
                if self.dialog_open(DialogKind::Product) || self.dialog_open(DialogKind::Price) {
                    self.close_dialog(ctx);
                }
                self.sale.editing = None;
                self.error(ctx, "This entry was deleted on the web", "Nothing was saved");
            }
            (_, WriteErr::Conflict(theirs)) => {
                let mine = match then {
                    PThen::SaveSale { .. } => self.sale.last_write.clone(),
                    PThen::SaveProduct { .. } => self.wl.last_write.clone(),
                    PThen::SavePrice { .. } => self.pl.last_write.clone(),
                    _ => None,
                };
                if let Some(mine) = mine {
                    self.conflict = Some(ConflictUi { mine, theirs });
                    self.open(ctx, DialogKind::Conflict);
                }
            }
            (_, WriteErr::Failed(m)) => self.error(ctx, "Couldn't save", &m),
        }
    }

    /// The icon-only refresh at the right end of a portal page's control row.
    /// Spins while syncing; muted red with the reason when the last sync failed.
    /// Shift+click reads everything again.
    pub(super) fn refresh_btn(&mut self, ui: &mut Ui, rect: Rect) {
        let k = t();
        let now = ui.input(|i| i.time);
        let pm = self.pm.clone();
        let spin = if pm.syncing && !w::reduce_motion() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            (now * std::f64::consts::TAU * 0.9) as f32
        } else {
            0.0
        };
        let color = if pm.error.is_some() && !pm.syncing { theme::mix(k.danger, 0.55, k.text_tertiary) } else { k.text_tertiary };
        let resp = TbBtn::new(Icon::Refresh).size(30.0, 30.0).icon_size(16.0).color(color).angle(spin).show_at(ui, rect, Id::unique("portal-refresh"));
        let tip = if pm.syncing {
            "Syncing…".to_string()
        } else if let Some(e) = &pm.error {
            e.clone()
        } else if let Some(t) = pm.synced_at {
            format!("Synced {}", ago(t))
        } else {
            "Sync".to_string()
        };
        let tip = if pm.queued > 0 { format!("{tip} · {} waiting to send", pm.queued) } else { tip };
        w::tip(&resp, &tip, Some("Shift+click: full"));
        if resp.clicked() && !pm.syncing {
            let full = ui.input(|i| i.modifiers.shift);
            self.portal.send(PCmd::Sync { full });
        }
    }

    /// Shown instead of a portal page until there is a sign-in.
    pub(super) fn portal_signed_out(&mut self, ui: &mut Ui, panel: Rect) -> bool {
        if self.pm.account.is_some() {
            return false;
        }
        let k = t();
        let title = w::text(ui, "Not signed in to the portal", theme::font(size::MD, 600), k.text_primary);
        let btn = Btn::new("Settings").icon(Icon::Gear, 15.0);
        let bw = btn.measure(ui);
        let h = title.size().y + 12.0 + 30.0;
        let top = panel.center().y - h / 2.0;
        w::put_center(ui.painter(), &title, pos2(panel.center().x, top + title.size().y / 2.0), k.text_primary);
        let br = Rect::from_min_size(pos2(panel.center().x - bw / 2.0, top + title.size().y + 12.0), vec2(bw, 30.0));
        if btn.id("portal-settings").show_at(ui, br).clicked() {
            let ctx = ui.ctx().clone();
            self.open(&ctx, DialogKind::Settings);
        }
        true
    }

    // ── Sheets ──

    pub(super) fn same_day_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let Some(sd) = &self.same_day else { return true };
        let date = sd.date.clone();
        let existing = sd.existing.clone();
        let this_year = chrono::Datelike::year(&crate::portal::shop_now().date());
        let title = format!("{} already has a sale", crate::portal::model::short_date(&date, this_year));
        let act = std::cell::Cell::new(0u8);
        let mut footer = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                if Btn::new("Edit that entry").kind(Kind::Primary).show(ui).clicked() {
                    act.set(1);
                }
                if Btn::new("Add as a separate entry").show(ui).clicked() {
                    act.set(2);
                }
            });
        };
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-same-day"), width: 460.0, phase, confirm: false, body_height: None, icon: None, title: &title },
            None,
            |ui| {
                let width = ui.available_width();
                for s in &existing {
                    figures_row(ui, width, &[("Sale", s.sale), ("Cost", s.cost), ("Profit", s.profit)], (!s.entered_by.is_empty()).then_some(s.entered_by.as_str()));
                }
            },
            Some(&mut footer),
        );
        match act.get() {
            1 => {
                if let Some(s) = existing.first() {
                    self.sale.start_edit(s);
                }
                self.same_day = None;
                true
            }
            2 => {
                self.same_day = None;
                self.send_new_sale(date);
                true
            }
            _ => out.close,
        }
    }

    pub(super) fn conflict_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let Some(c) = &self.conflict else { return true };
        let theirs = c.theirs.clone();
        let mine = c.mine.clone();
        let act = std::cell::Cell::new(0u8);
        let mut footer = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                if Btn::new("Re-apply my changes").kind(Kind::Primary).show(ui).clicked() {
                    act.set(1);
                }
                if Btn::new("Keep the web version").show(ui).clicked() {
                    act.set(2);
                }
            });
        };
        let is_sale = matches!(mine, PWrite::UpdateSale { .. });
        let is_price = matches!(mine, PWrite::UpdatePrice { .. });
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-conflict"), width: 480.0, phase, confirm: false, body_height: None, icon: None, title: "Changed on the web" },
            None,
            |ui| {
                let width = ui.available_width();
                if is_sale {
                    let s = Sale::from_doc(&theirs, false);
                    figures_row(ui, width, &[("Sale", s.sale), ("Cost", s.cost), ("Profit", s.profit)], None);
                } else if is_price {
                    let p = crate::portal::PriceItem::from_doc(&theirs, false);
                    let k = t();
                    let lines = [("Brand", p.brand.clone()), ("Type", p.typ.clone()), ("Model", p.model.clone()), ("Price", money(p.price as f64)), ("Notes", p.notes.clone())];
                    for (l, v) in lines.iter().filter(|(_, v)| !v.trim().is_empty()) {
                        let (r, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
                        let gl = w::text(ui, l, font(size::SM, 400), k.text_tertiary);
                        w::put_left(ui.painter(), &gl, r.left(), r.center().y, k.text_tertiary);
                        let gv = w::trunc(ui, v, font(size::BASE, 400), k.text_primary, width - 80.0);
                        w::put_left(ui.painter(), &gv, r.left() + 80.0, r.center().y, k.text_primary);
                    }
                } else {
                    let p = crate::portal::Product::from_doc(&theirs, false);
                    let k = t();
                    let lines = [("Item", p.desc.clone()), ("Shop", p.shop.clone()), ("Serial", p.sn.clone()), ("Note", p.note.clone()), ("Date", format!("{} {}", p.date_display(), p.time_label))];
                    for (l, v) in lines.iter().filter(|(_, v)| !v.trim().is_empty()) {
                        let (r, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
                        let gl = w::text(ui, l, font(size::SM, 400), k.text_tertiary);
                        w::put_left(ui.painter(), &gl, r.left(), r.center().y, k.text_tertiary);
                        let gv = w::trunc(ui, v, font(size::BASE, 400), k.text_primary, width - 80.0);
                        w::put_left(ui.painter(), &gv, r.left() + 80.0, r.center().y, k.text_primary);
                    }
                }
            },
            Some(&mut footer),
        );
        match act.get() {
            1 => {
                let w = match mine {
                    PWrite::UpdateSale { id, date, sale, cost, profit, .. } => PWrite::UpdateSale { id, base: theirs.update_time.clone(), date, sale, cost, profit },
                    PWrite::UpdateProduct { id, shop, desc, sn, note, when, .. } => PWrite::UpdateProduct { id, base: theirs.update_time.clone(), shop, desc, sn, note, when },
                    PWrite::UpdatePrice { id, brand, typ, model, price, notes, .. } => PWrite::UpdatePrice { id, base: theirs.update_time.clone(), brand, typ, model, price, notes },
                    other => other,
                };
                let then = if is_price {
                    let before = crate::portal::PriceItem::from_doc(&theirs, false);
                    self.pl.saving = true;
                    self.pl.last_write = Some(w.clone());
                    let label = match &w {
                        PWrite::UpdatePrice { model, .. } => format!("“{model}”"),
                        _ => String::new(),
                    };
                    PThen::SavePrice { id: before.id.clone(), before: Some(before), label }
                } else if is_sale {
                    let before = Sale::from_doc(&theirs, false);
                    self.sale.saving = true;
                    self.sale.last_write = Some(w.clone());
                    PThen::SaveSale { id: before.id.clone(), edit: Some(before) }
                } else {
                    self.wl.last_write = Some(w.clone());
                    PThen::SaveProduct { edit: true }
                };
                self.conflict = None;
                self.pwrite(w, then);
                true
            }
            2 => {
                self.conflict = None;
                if is_sale {
                    self.sale.clear();
                }
                true
            }
            _ => out.close,
        }
    }
}

/// "Sale 12,000 · Cost 10,000 · Profit 2,000" as three label/value pairs on one line.
fn figures_row(ui: &mut Ui, width: f32, items: &[(&str, f64)], by: Option<&str>) {
    let k = t();
    let (r, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let p = ui.painter();
    let mut x = r.left();
    for (l, v) in items {
        let gl = w::text(ui, l, font(size::SM, 400), k.text_tertiary);
        w::put_left(p, &gl, x, r.center().y, k.text_tertiary);
        x += gl.size().x + 6.0;
        let gv = w::text(ui, &money(*v), num(size::BASE, 500), k.text_primary);
        w::put_left(p, &gv, x, r.center().y, k.text_primary);
        x += gv.size().x + 18.0;
    }
    if let Some(b) = by {
        let g = w::trunc(ui, b, font(size::XS, 400), k.text_tertiary, (r.right() - x).max(0.0));
        w::put_left(p, &g, r.right() - g.size().x, r.center().y, k.text_tertiary);
    }
}

fn capitalize_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_groups_thousands() {
        assert_eq!(money(0.0), "0");
        assert_eq!(money(12500.0), "12,500");
        assert_eq!(money(1234567.5), "1,234,567.5");
        assert_eq!(money(-950.25), "-950.25");
    }
}
