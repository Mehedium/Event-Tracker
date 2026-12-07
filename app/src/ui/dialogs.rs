//! New entry, Entry (one incident's timeline), Shops and History dialogs.

use egui::{pos2, vec2, Align, Context, Id, Layout, Rect, Sense, Ui};

use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase};
use super::shoplist::{Pick, Selected, ShopList};
use super::theme::{self, dark, fade, font, num, size, t};
use super::widgets::{self as w, Btn, Input, Kind, TbBtn, TextArea};
use super::{App, ConfirmRun, DialogKind, Then};
use crate::format;
use crate::worker::{HistoryRow, Op};

pub const PALETTE: [&str; 20] = [
    "#1D4ED8", "#DC2626", "#047857", "#6D28D9", "#C2410C", "#0F766E", "#BE185D", "#4338CA", "#0369A1", "#15803D", "#78350F", "#581C87", "#9F1239", "#334155",
    "#065F46", "#92400E", "#831843", "#1E40AF", "#3F6212", "#5B21B6",
];

#[derive(Default)]
pub struct NewEntry {
    /// Picked shop: name and colour (None = a new shop, drawn in the tertiary colour).
    pub shop: Option<(String, Option<String>)>,
    pub notes: String,
    pub saving: bool,
    pub missing: bool,
    pub list: ShopList,
    pub focus_list: bool,
    pub focus_notes: bool,
}

#[derive(Default)]
pub struct EntryUi {
    pub id: i64,
    pub editing: Option<usize>,
    pub draft: String,
    pub add: String,
    /// The shop popover, opened at this time.
    pub shop_open: Option<f64>,
    pub shop_anchor: Option<Rect>,
    pub list: ShopList,
    pub focus_add: bool,
    pub focus_edit: bool,
    pub scroll_end: bool,
}

#[derive(Default)]
pub struct ShopsUi {
    pub name: String,
    pub error: Option<String>,
    /// Shop being renamed and the draft name.
    pub renaming: Option<(i64, String)>,
    pub focus_rename: bool,
    /// Palette popover: shop id, anchor, opened at.
    pub colors: Option<(i64, Rect, f64)>,
    pub focus_name: bool,
}

#[derive(Default)]
pub struct HistoryUi {
    pub records: Option<Vec<HistoryRow>>,
    pub tab: usize,
    pub q: String,
    pub focus_search: bool,
}

const TABS: [(&str, &str); 5] = [("all", "All"), ("resolved", "Resolved"), ("reopened", "Reopened"), ("updated", "Updated"), ("deleted", "Deleted")];

/// `.field__label`
pub(super) fn field_label(ui: &mut Ui, s: &str) {
    let k = t();
    let g = w::text(ui, s, font(size::SM, 500), k.text_secondary);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, k.text_secondary);
}

/// `.field__error`
pub(super) fn field_error(ui: &mut Ui, s: &str) {
    let k = t();
    let g = w::wrapped(ui, s, font(size::XS, 400), k.danger, ui.available_width(), 0, None);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, k.danger);
}

/// Text that wraps, keeps newlines and can be selected (`.selectable`, pre-wrap).
fn selectable_text(ui: &mut Ui, s: &str, f: egui::FontId, color: egui::Color32, line_h: f32, width: f32) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    let mut fmt = egui::TextFormat::simple(f, color);
    fmt.line_height = Some(line_h);
    job.append(s, 0.0, fmt);
    job.wrap.max_width = width;
    job.wrap.break_anywhere = false;
    // Left-aligned like the CSS block (add_sized would centre it).
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_max_width(width);
        ui.add(egui::Label::new(job).selectable(true).wrap())
    })
    .inner
}

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some((kind, life)) = self.dialog else { return };
        let now = ctx.input(|i| i.time);
        if life.done(now, 0.22) {
            self.dialog = None;
            return;
        }
        let phase = life.phase(now, 0.22);
        if phase.t < 1.0 || phase.closing {
            ctx.request_repaint();
        }
        let close = match kind {
            DialogKind::New => self.new_entry_dialog(ctx, phase),
            DialogKind::Entry => self.entry_dialog(ctx, phase),
            DialogKind::Shops => self.shops_dialog(ctx, phase),
            DialogKind::History => self.history_dialog(ctx, phase),
            DialogKind::Data => self.data_dialog(ctx, phase),
            DialogKind::Updates => self.updates_dialog(ctx, phase),
            DialogKind::Settings => self.settings_dialog(ctx, phase),
            DialogKind::Product => self.product_dialog(ctx, phase),
            DialogKind::SameDay => self.same_day_dialog(ctx, phase),
            DialogKind::Conflict => self.conflict_dialog(ctx, phase),
        };
        if close && !(kind == DialogKind::Updates && self.upd.progress.is_some()) {
            self.close_dialog(ctx);
        }
    }

    // ── New entry ──────────────────────────────────────────────────────────

    fn new_entry_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let shops = self.model.shops.clone();
        let save = std::cell::Cell::new(false);
        let cancel = std::cell::Cell::new(false);
        let can_save = self.new_entry.shop.is_some() && !self.new_entry.saving;
        let mut footer = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                let s = Btn::new("Save").kind(Kind::Primary).enabled(can_save).show(ui);
                w::tip(&s, "Save", Some("Enter"));
                if s.clicked() {
                    save.set(true);
                }
                if Btn::new("Cancel").show(ui).clicked() {
                    cancel.set(true);
                }
            });
        };
        let st = &mut self.new_entry;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-new"), width: 500.0, phase, confirm: false, body_height: None, title: "New entry" },
            None,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 6.0;
                field_label(ui, "Shop");
                if let Some((name, color)) = st.shop.clone() {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
                    let p = ui.painter();
                    w::fill(p, r, 8.0, k.input_bg);
                    w::ring(p, r, 8.0, 1.0, k.input_border);
                    let c = color.as_deref().map(w::shop_color).unwrap_or(k.text_tertiary);
                    let pw = w::pill_width(ui, &name).min(width - 40.0);
                    w::shop_pill_at(ui, p, Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - 11.0), vec2(pw, 22.0)), &name, c);
                    w::icon(p, pos2(r.right() - 10.0 - 7.0, r.center().y), 14.0, Icon::ChevronDown, k.text_tertiary);
                    w::tip(&resp, "Change shop", None);
                    if resp.clicked() {
                        st.shop = None;
                        st.list = ShopList::new("new-shops");
                    }
                } else {
                    if std::mem::take(&mut st.focus_list) {
                        st.list = ShopList::new("new-shops");
                    }
                    if let Some(p) = st.list.show(ui, &shops, Selected::Nothing, true, false, "Search shops", 248.0) {
                        match p {
                            Pick::Shop(_, name, color) => st.shop = Some((name, Some(color))),
                            Pick::New(name) => st.shop = Some((name, None)),
                            Pick::All => {}
                        }
                        st.focus_notes = true;
                    }
                }
                if st.shop.is_some() {
                    ui.add_space(6.0);
                    field_label(ui, "Notes");
                    let id = Id::unique("new-notes");
                    w::take_focus(ui, &mut st.focus_notes, id);
                    let o = TextArea { id, value: &mut st.notes, rows: 8, invalid: st.missing }.show(ui, width);
                    if o.changed {
                        st.missing = false;
                    }
                    if o.enter {
                        save.set(true);
                    }
                    if st.missing {
                        field_error(ui, "Write a note first");
                    }
                }
            },
            Some(&mut footer),
        );
        if save.get() && self.new_entry.shop.is_some() && !self.new_entry.saving {
            if self.new_entry.notes.trim().is_empty() {
                self.new_entry.missing = true;
                self.new_entry.focus_notes = true;
            } else {
                self.new_entry.saving = true;
                let (shop, _) = self.new_entry.shop.clone().unwrap_or_default();
                let notes = self.new_entry.notes.clone();
                self.run(Op::AddEvent { shop, notes }, Then::AddEvent);
            }
        }
        out.close || cancel.get()
    }

    // ── Entry ──────────────────────────────────────────────────────────────

    fn entry_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let Some(row) = self.model.row(self.entry.id).cloned() else {
            return true;
        };
        let label = self.label(row.ev.id);
        let done = row.done();
        let acts: std::cell::RefCell<Vec<EntryAct>> = Default::default();
        let now = ctx.input(|i| i.time);

        let shop_open = self.entry.shop_open.is_some();
        let mut title_extra = |ui: &mut Ui| {
            // `.shop-switch`: pill + chevron in a round hover target.
            let name = &row.ev.shop_name;
            let pw = w::pill_width(ui, name).min(ui.available_width() - 30.0).max(30.0);
            let wdt = 3.0 + pw + 4.0 + 13.0 + 6.0;
            let (r, resp) = ui.allocate_exact_size(vec2(wdt, 28.0), Sense::click());
            let h = w::anim(ui, Id::unique("shop-switch-h"), resp.hovered() || shop_open, w::T_FAST);
            w::fill(ui.painter(), r, 14.0, fade(k.state_hover, h));
            w::shop_pill_at(ui, ui.painter(), Rect::from_min_size(pos2(r.left() + 3.0, r.center().y - 11.0), vec2(pw, 22.0)), name, w::shop_color(&row.ev.shop_color));
            w::icon(ui.painter(), pos2(r.left() + 3.0 + pw + 4.0 + 6.5, r.center().y), 13.0, Icon::ChevronDown, k.text_tertiary);
            w::tip(&resp, "Change shop", None);
            if resp.clicked() {
                acts.borrow_mut().push(EntryAct::ToggleShop(r));
            }
        };
        let mut footer = |ui: &mut Ui| {
            if let (true, Some(l)) = (done, row.resolved_label.as_deref()) {
                let g = w::text(ui, &format!("Resolved {l}"), num(size::XS, 400), k.text_tertiary);
                let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, k.text_tertiary);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = if done { Btn::new("Reopen").icon(Icon::Undo, 14.0) } else { Btn::new("Done").icon(Icon::Check, 14.0).kind(Kind::Done) };
                if b.show(ui).clicked() {
                    acts.borrow_mut().push(if done { EntryAct::Reopen } else { EntryAct::Resolve });
                }
            });
        };
        let st = &mut self.entry;
        let screen_h = ctx.content_rect().height();
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-entry"), width: 620.0, phase, confirm: false, body_height: None, title: &label },
            Some(&mut title_extra),
            |ui| {
                let width = ui.available_width();
                // Timeline.
                let max_h = (screen_h * 0.52).min(460.0);
                let scroll_end = std::mem::take(&mut st.scroll_end);
                egui::ScrollArea::vertical().id_salt("timeline").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                    if row.entries.is_empty() {
                        let g = w::text(ui, "No updates", font(size::XS, 400), k.text_tertiary);
                        let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y + 24.0), Sense::hover());
                        ui.painter().galley(pos2(r.left() + 10.0, r.top() + 12.0), g, k.text_tertiary);
                    }
                    for (i, e) in row.entries.iter().enumerate() {
                        let editing = st.editing == Some(i);
                        let top = ui.cursor().top();
                        let left = ui.max_rect().left();
                        let bg = ui.painter().add(egui::Shape::Noop);
                        // Head: number badge, time, hover tools.
                        let (head, _) = ui.allocate_exact_size(vec2(width, 8.0 + 22.0), Sense::hover());
                        let hy = head.top() + 8.0 + 11.0;
                        let p = ui.painter().clone();
                        let ng = w::text(ui, &(i + 1).to_string(), num(size::XS2, 600), k.text_secondary);
                        let nw = (ng.size().x + 10.0).max(18.0);
                        let nr = Rect::from_min_size(pos2(head.left() + 10.0, hy - 9.0), vec2(nw, 18.0));
                        w::fill(&p, nr, 9.0, k.control_bg);
                        w::put_center(&p, &ng, nr.center(), k.text_secondary);
                        let tg = w::text(ui, &row.entry_times[i], num(size::XS, 400), k.text_tertiary);
                        w::put_left(&p, &tg, nr.right() + 8.0, hy, k.text_tertiary);
                        // Body: text or the inline editor.
                        #[allow(clippy::needless_late_init)]
                        let text_rect;
                        if editing {
                            ui.add_space(-4.0 + 6.0);
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(left + 10.0, ui.cursor().top()), vec2(width - 20.0, 400.0))));
                            child.spacing_mut().item_spacing = vec2(6.0, 8.0);
                            let id = Id::unique(("edit", i));
                            if w::take_focus(&child, &mut st.focus_edit, id) {
                                w::set_cursor(&child, id, st.draft.chars().count(), false);
                            }
                            let o = TextArea { id, value: &mut st.draft, rows: 3, invalid: false }.show(&mut child, width - 20.0);
                            if o.enter && !st.draft.trim().is_empty() {
                                acts.borrow_mut().push(EntryAct::SaveEdit(i));
                            }
                            // A fixed-height strip: `with_layout` would centre the buttons in
                            // the child's whole 400 px height.
                            child.allocate_ui_with_layout(vec2(width - 20.0, 26.0), Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                                if Btn::new("Save").sm().kind(Kind::Primary).enabled(!st.draft.trim().is_empty()).show(ui).clicked() {
                                    acts.borrow_mut().push(EntryAct::SaveEdit(i));
                                }
                                if Btn::new("Cancel").sm().show(ui).clicked() {
                                    acts.borrow_mut().push(EntryAct::CancelEdit);
                                }
                            });
                            let used = child.min_rect();
                            ui.allocate_exact_size(vec2(width, used.height() + 8.0), Sense::hover());
                            text_rect = used;
                        } else {
                            ui.add_space(-4.0 + 2.0);
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(left + 10.0 + 26.0, ui.cursor().top()), vec2(width - 20.0 - 26.0, 10_000.0))));
                            selectable_text(&mut child, &e.text, font(size::BASE, 400), k.text_primary, w::LINE, width - 20.0 - 26.0);
                            let used = child.min_rect();
                            ui.allocate_exact_size(vec2(width, used.height() + 8.0), Sense::hover());
                            text_rect = used;
                        }
                        let rr = Rect::from_min_max(pos2(left, top), pos2(left + width, text_rect.bottom() + 8.0));
                        // While editing, the row must not take clicks: registered after the
                        // editor, it would sit on top of the text box and Save/Cancel.
                        let resp = ui.interact(rr, Id::unique(("upd", i)), if editing { Sense::hover() } else { Sense::click() });
                        let hovered = resp.contains_pointer();
                        let fill = if editing { k.state_selected } else if hovered { k.state_hover } else { egui::Color32::TRANSPARENT };
                        ui.painter().set(bg, egui::Shape::rect_filled(rr, 8.0, fill));
                        if !editing {
                            let op = w::anim(ui, Id::unique(("updtools", i)), hovered, w::T_FAST);
                            let dr = Rect::from_min_size(pos2(head.right() - 10.0 - 26.0, hy - 13.0), vec2(26.0, 26.0));
                            let er = dr.translate(vec2(-28.0, 0.0));
                            let eb = TbBtn::new(Icon::Pencil).size(26.0, 26.0).radius(7.0).icon_size(14.0).show_faded(ui, er, Id::unique(("ued", i)), op);
                            w::tip(&eb, "Edit", None);
                            let db = TbBtn::new(Icon::Trash).size(26.0, 26.0).radius(7.0).icon_size(14.0).danger().show_faded(ui, dr, Id::unique(("udel", i)), op);
                            w::tip(&db, "Delete", None);
                            if eb.clicked() && op > 0.01 {
                                acts.borrow_mut().push(EntryAct::StartEdit(i));
                            } else if db.clicked() && op > 0.01 {
                                acts.borrow_mut().push(EntryAct::DeleteEntry(i));
                            } else if resp.double_clicked() {
                                acts.borrow_mut().push(EntryAct::StartEdit(i));
                            }
                        }
                    }
                    if scroll_end {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                });
                // Add row.
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let add_btn = Btn::new("Add").kind(Kind::Primary).enabled(!st.add.trim().is_empty());
                let bw = add_btn.measure(ui);
                let ir = Rect::from_min_max(r.min, pos2(r.right() - bw - 8.0, r.bottom()));
                let id = Id::unique("entry-add");
                w::take_focus(ui, &mut st.focus_add, id);
                let o = Input::new(id, &mut st.add).placeholder("Add an update").show_at(ui, ir);
                let br = Rect::from_min_max(pos2(r.right() - bw, r.top()), r.max);
                if add_btn.id("entry-add-btn").show_at(ui, br).clicked() || (o.enter && !st.add.trim().is_empty()) {
                    acts.borrow_mut().push(EntryAct::Add);
                }
            },
            Some(&mut footer),
        );

        // The shop popover.
        if let (Some(at), Some(anchor)) = (self.entry.shop_open, self.entry.shop_anchor) {
            let shops = self.model.shops.clone();
            let cur = row.ev.shop_id;
            let list = &mut self.entry.list;
            let pop = overlay::popover(ctx, Id::unique("pop-entry-shop"), anchor, 280.0, at, |ui| list.show(ui, &shops, Selected::Shop(cur), true, false, "Search shops", 260.0));
            if let Some(p) = pop.inner {
                self.entry.shop_open = None;
                let name = match p {
                    Pick::Shop(id, name, _) if id != cur => Some(name),
                    Pick::New(name) => Some(name),
                    _ => None,
                };
                if let Some(name) = name {
                    let what = if self.pos.contains_key(&row.ev.id) { label.clone() } else { "this entry".into() };
                    self.ask(ctx, format!("Move {what} to {name}?"), "Move", false, ConfirmRun::Move { id: row.ev.id, shop: name });
                }
            } else if pop.dismiss {
                self.entry.shop_open = None;
            }
        }

        for a in acts.into_inner() {
            match a {
                EntryAct::ToggleShop(r) => {
                    if self.entry.shop_open.take().is_none() {
                        self.entry.shop_open = Some(now);
                        self.entry.shop_anchor = Some(r);
                        self.entry.list = ShopList::new("entry-shops");
                    }
                }
                EntryAct::Resolve => self.resolve(row.ev.id),
                EntryAct::Reopen => self.reopen(row.ev.id),
                EntryAct::StartEdit(i) => {
                    self.entry.editing = Some(i);
                    self.entry.draft = row.entries.get(i).map(|e| e.text.clone()).unwrap_or_default();
                    self.entry.focus_edit = true;
                }
                EntryAct::CancelEdit => self.entry.editing = None,
                EntryAct::SaveEdit(i) => {
                    if !self.entry.draft.trim().is_empty() {
                        let text = self.entry.draft.clone();
                        self.run(Op::EditEntry { id: row.ev.id, index: i, text }, Then::EditEntry);
                    }
                }
                EntryAct::DeleteEntry(i) => self.run(Op::DeleteEntry { id: row.ev.id, index: i }, Then::DeleteEntry { index: i }),
                EntryAct::Add => {
                    let text = self.entry.add.clone();
                    if !text.trim().is_empty() {
                        self.run(Op::AddEntry { id: row.ev.id, text }, Then::AddEntry);
                    }
                }
            }
        }
        out.close
    }

    // ── Shops ──────────────────────────────────────────────────────────────

    fn shops_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let mut shops = self.model.shops.clone();
        shops.sort_by_key(|s| s.name.to_lowercase());
        let mut acts: Vec<ShopAct> = Vec::new();
        let st = &mut self.shops_ui;
        let screen_h = ctx.content_rect().height();
        let colors_for = st.colors.map(|c| c.0);
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-shops"), width: 500.0, phase, confirm: false, body_height: None, title: "Shops" },
            None,
            |ui| {
                let width = ui.available_width();
                // Add a shop.
                ui.spacing_mut().item_spacing.y = 6.0;
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let add_btn = Btn::new("Add").kind(Kind::Primary).enabled(!st.name.trim().is_empty());
                let bw = add_btn.measure(ui);
                let id = Id::unique("shop-new");
                w::take_focus(ui, &mut st.focus_name, id);
                let o = Input::new(id, &mut st.name).placeholder("New shop name").invalid(st.error.is_some()).show_at(ui, Rect::from_min_max(r.min, pos2(r.right() - bw - 8.0, r.bottom())));
                if o.changed {
                    st.error = None;
                }
                if add_btn.id("shop-add").show_at(ui, Rect::from_min_max(pos2(r.right() - bw, r.top()), r.max)).clicked() || (o.enter && !st.name.trim().is_empty()) {
                    acts.push(ShopAct::Add);
                }
                if let Some(e) = &st.error {
                    field_error(ui, e);
                }
                ui.add_space(6.0);
                // Rows.
                let max_h = (screen_h * 0.56).min(480.0);
                egui::ScrollArea::vertical().id_salt("shop-rows").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
                    for s in &shops {
                        let (rr, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
                        if !ui.is_rect_visible(rr) {
                            continue;
                        }
                        let hovered = resp.contains_pointer();
                        if hovered {
                            w::fill(ui.painter(), rr, 8.0, k.state_hover);
                        }
                        let cy = rr.center().y;
                        // Swatch.
                        let sw = Rect::from_center_size(pos2(rr.left() + 8.0 + 9.0, cy), vec2(18.0, 18.0));
                        let sresp = ui.interact(sw, Id::unique(("swatch", s.id)), Sense::click());
                        let sh = w::anim(ui, Id::unique(("swh", s.id)), sresp.hovered() || colors_for == Some(s.id), w::T_FAST);
                        let p = ui.painter();
                        if sh > 0.0 {
                            p.circle_filled(sw.center(), 9.0 + 3.0, fade(k.state_pressed, sh));
                        }
                        p.circle_filled(sw.center(), 9.0, w::shop_color(&s.color));
                        p.circle_stroke(sw.center(), 8.5, egui::Stroke::new(1.0, theme::rgba(0, 0, 0, 0.12)));
                        w::tip(&sresp, "Color", None);
                        if sresp.clicked() {
                            acts.push(ShopAct::Colors(s.id, sw));
                        }
                        // Tools (on hover), count, name.
                        let op = w::anim(ui, Id::unique(("shtools", s.id)), hovered, w::T_FAST);
                        let dr = Rect::from_min_size(pos2(rr.right() - 4.0 - 28.0, cy - 14.0), vec2(28.0, 28.0));
                        let er = dr.translate(vec2(-30.0, 0.0));
                        let renaming = st.renaming.as_ref().is_some_and(|r| r.0 == s.id);
                        let eb = TbBtn::new(Icon::Pencil).size(28.0, 28.0).radius(7.0).icon_size(15.0).show_faded(ui, er, Id::unique(("shren", s.id)), op);
                        w::tip(&eb, "Rename", None);
                        let db = TbBtn::new(Icon::Trash).size(28.0, 28.0).radius(7.0).icon_size(15.0).danger().show_faded(ui, dr, Id::unique(("shdel", s.id)), op);
                        w::tip(&db, "Delete", None);
                        let count = format::plural(s.total_events as usize, "entry", "entries");
                        let cg = w::text(ui, &count, num(size::XS, 400), k.text_tertiary);
                        let cx = er.left() - 10.0 - cg.size().x;
                        w::put_left(ui.painter(), &cg, cx, cy, k.text_tertiary);
                        let name_r = Rect::from_min_max(pos2(sw.right() + 10.0, cy - 15.0), pos2(cx - 10.0, cy + 15.0));
                        if renaming {
                            let rid = Id::unique(("rename", s.id));
                            let focus = w::take_focus(ui, &mut st.focus_rename, rid);
                            let draft = &mut st.renaming.as_mut().map(|r| &mut r.1);
                            if let Some(d) = draft {
                                if focus {
                                    w::set_cursor(ui, rid, d.chars().count(), true);
                                }
                                let o = Input::new(rid, d).show_at(ui, name_r);
                                if o.enter || o.resp.lost_focus() {
                                    acts.push(ShopAct::Rename(s.id, s.name.clone(), s.color.clone()));
                                }
                            }
                        } else {
                            let g = w::trunc(ui, &s.name, font(size::BASE, 500), k.text_primary, name_r.width());
                            w::put_left(ui.painter(), &g, name_r.left(), cy, k.text_primary);
                            let nr = ui.interact(Rect::from_min_size(name_r.min, vec2(g.size().x, name_r.height())), Id::unique(("shname", s.id)), Sense::click());
                            if nr.double_clicked() {
                                acts.push(ShopAct::StartRename(s.id, s.name.clone()));
                            }
                        }
                        if eb.clicked() && op > 0.01 {
                            acts.push(ShopAct::StartRename(s.id, s.name.clone()));
                        }
                        if db.clicked() && op > 0.01 {
                            acts.push(ShopAct::Delete(s.id, s.name.clone(), s.total_events));
                        }
                    }
                });
            },
            None,
        );

        // Palette popover.
        if let Some((sid, anchor, at)) = self.shops_ui.colors {
            let cur = self.model.shops.iter().find(|s| s.id == sid).cloned();
            if let Some(shop) = cur {
                let mut picked = None;
                let mut custom = false;
                let pop = overlay::popover(ctx, Id::unique("pop-palette"), anchor, 232.0, at, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(222.0, 6.0 + 3.0 * 24.0 + 2.0 * 6.0 + 6.0), Sense::hover());
                    let cell = (r.width() - 12.0 - 6.0 * 6.0) / 7.0;
                    for i in 0..21 {
                        let (row, col) = (i / 7, i % 7);
                        let c = pos2(r.left() + 6.0 + col as f32 * (cell + 6.0) + cell / 2.0, r.top() + 6.0 + row as f32 * 30.0 + 12.0);
                        let sr = Rect::from_center_size(c, vec2(24.0, 24.0));
                        let resp = ui.interact(sr, Id::unique(("pal", i)), Sense::click());
                        let p = ui.painter();
                        if let Some(&hexs) = PALETTE.get(i) {
                            if hexs.eq_ignore_ascii_case(&shop.color) {
                                p.circle_filled(c, 12.0 + 4.0, k.text_primary);
                                p.circle_filled(c, 12.0 + 2.0, k.surface_overlay);
                            }
                            p.circle_filled(c, 12.0, w::shop_color(hexs));
                            p.circle_stroke(c, 11.5, egui::Stroke::new(1.0, theme::rgba(0, 0, 0, 0.12)));
                            if resp.clicked() {
                                picked = Some(hexs);
                            }
                        } else {
                            let h = w::anim(ui, Id::unique("pal-custom-h"), resp.hovered(), w::T_FAST);
                            p.circle_filled(c, 12.0 + 3.0 * h, fade(k.state_pressed, h));
                            p.circle_filled(c, 12.0, k.control_bg);
                            p.circle_stroke(c, 11.5, egui::Stroke::new(1.0, theme::rgba(0, 0, 0, 0.12)));
                            w::icon(p, c, 14.0, Icon::Plus, k.text_secondary);
                            w::tip(&resp, "Custom color", None);
                            if resp.clicked() {
                                custom = true;
                            }
                        }
                    }
                });
                if let Some(hexs) = picked {
                    self.shops_ui.colors = None;
                    if hexs != shop.color {
                        self.run(Op::UpdateShop { id: shop.id, name: shop.name.clone(), color: hexs.into() }, Then::UpdateShop { rename: false });
                    }
                } else if custom {
                    self.shops_ui.colors = None;
                    super::data::pick_color(self.hwnd, self.tx.clone(), shop.id, shop.color.clone());
                } else if pop.dismiss {
                    self.shops_ui.colors = None;
                }
            } else {
                self.shops_ui.colors = None;
            }
        }

        let now = ctx.input(|i| i.time);
        for a in acts {
            match a {
                ShopAct::Add => {
                    let n = self.shops_ui.name.trim().to_owned();
                    if !n.is_empty() {
                        self.run(Op::AddShop { name: n }, Then::AddShop);
                    }
                }
                ShopAct::Colors(id, r) => {
                    self.shops_ui.colors = if self.shops_ui.colors.is_some_and(|c| c.0 == id) { None } else { Some((id, r, now)) };
                }
                ShopAct::StartRename(id, name) => {
                    self.shops_ui.renaming = Some((id, name));
                    self.shops_ui.focus_rename = true;
                }
                ShopAct::Rename(id, old, color) => {
                    let draft = self.shops_ui.renaming.as_ref().filter(|r| r.0 == id).map(|r| r.1.trim().to_owned());
                    match draft {
                        Some(n) if !n.is_empty() && n != old => self.run(Op::UpdateShop { id, name: n, color }, Then::UpdateShop { rename: true }),
                        Some(_) => self.shops_ui.renaming = None,
                        None => {}
                    }
                }
                ShopAct::Delete(id, name, n) => {
                    let title = match n {
                        0 => format!("Delete {name}?"),
                        1 => format!("Delete {name} and its entry?"),
                        _ => format!("Delete {name} and its {n} entries?"),
                    };
                    self.ask(ctx, title, "Delete", true, ConfirmRun::DeleteShop { id, name, had: n });
                }
            }
        }
        out.close
    }

    // ── History ────────────────────────────────────────────────────────────

    fn history_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let screen = ctx.content_rect();
        let body_h = (screen.height() * 0.7).min(640.0) - 24.0;
        let narrow = screen.width() < 760.0;
        let st = &mut self.history;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-history"), width: 700.0, phase, confirm: false, body_height: Some(body_h), title: "History" },
            None,
            |ui| {
                let width = ui.available_width();
                let recs: &[HistoryRow] = st.records.as_deref().unwrap_or(&[]);
                let mut counts = [recs.len(), 0, 0, 0, 0];
                for r in recs {
                    if let Some(i) = TABS.iter().position(|t| t.0 == r.rec.action_type) {
                        counts[i] += 1;
                    }
                }
                // Tabs + search on one row (search wraps below when there's no room).
                let items: Vec<(&str, usize)> = TABS.iter().zip(counts).map(|(t, c)| (t.1, c)).collect();
                let top = ui.cursor().top();
                let seg = ui.scope(|ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| w::segmented(ui, Id::unique("hist-tabs"), &items, &mut st.tab)).inner
                });
                let seg_w = seg.inner.rect.width();
                let sid = Id::unique("hist-search");
                w::take_focus(ui, &mut st.focus_search, sid);
                let room = width - seg_w - 8.0;
                let sr = if room >= 160.0 && !narrow {
                    Rect::from_min_size(pos2(ui.max_rect().left() + seg_w + 8.0, top), vec2(room, 30.0))
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                    r
                };
                Input::new(sid, &mut st.q).placeholder("Search").icon(Icon::Search).show_at(ui, sr);

                let needle = st.q.trim().to_lowercase();
                let tab = TABS[st.tab].0;
                let shown: Vec<&HistoryRow> = recs.iter().filter(|r| (tab == "all" || r.rec.action_type == tab) && (needle.is_empty() || r.haystack.contains(&needle))).collect();
                if st.records.is_some() && shown.is_empty() {
                    let g = w::text(ui, if needle.is_empty() { "Nothing here yet" } else { "Nothing matches" }, font(size::MD, 600), k.text_primary);
                    let (r, _) = ui.allocate_exact_size(vec2(width, 48.0 + g.size().y + 48.0), Sense::hover());
                    w::put_center(ui.painter(), &g, r.center(), k.text_primary);
                    return;
                }
                egui::ScrollArea::vertical().id_salt("hist-list").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let left = ui.max_rect().left();
                    for (i, r) in shown.iter().enumerate() {
                        let main_x = if narrow { left + 8.0 } else { left + 8.0 + 128.0 + 12.0 };
                        let main_w = left + width - 8.0 - main_x;
                        let text_g = w::wrapped(ui, &r.text, font(size::BASE, 400), k.text_secondary, main_w - if r.more > 0 { 30.0 } else { 0.0 }, 2, Some(w::SNUG));
                        let line_h = 22.0;
                        let time_h = if narrow { 15.0 + 2.0 } else { 0.0 };
                        let h = 8.0 + time_h + line_h + 4.0 + text_g.size().y + 8.0;
                        let (rr, resp) = ui.allocate_exact_size(vec2(width, h.ceil()), Sense::hover());
                        if !ui.is_rect_visible(rr) {
                            continue;
                        }
                        let p = ui.painter();
                        if resp.contains_pointer() {
                            w::fill(p, rr, 8.0, k.state_hover);
                        }
                        if i > 0 {
                            p.hline(rr.left()..=rr.right(), rr.top() - 0.5, egui::Stroke::new(1.0, k.divider));
                        }
                        let tg = w::text(ui, &r.when, num(size::XS, 400), k.text_tertiary);
                        p.galley(pos2(rr.left() + 8.0, rr.top() + 8.0 + 3.0), tg, k.text_tertiary);
                        let ly = rr.top() + 8.0 + time_h + line_h / 2.0;
                        let mut x = main_x;
                        if st.tab == 0 {
                            let (label, c) = match r.rec.action_type.as_str() {
                                "resolved" => ("Resolved", k.success),
                                "reopened" => ("Reopened", k.warning),
                                "updated" => ("Updated", k.accent),
                                "deleted" => ("Deleted", k.danger),
                                _ => ("", k.neutral),
                            };
                            let label = if label.is_empty() { capitalize(&r.rec.action_type) } else { label.to_owned() };
                            let g = w::text(ui, &label, font(size::XS, 500), c);
                            let br = Rect::from_min_size(pos2(x, ly - 9.0), vec2((g.size().x + 12.0).ceil(), 18.0));
                            w::fill(p, br, 4.0, theme::with_alpha(c, if dark() { 0.13 } else { 0.10 }));
                            w::put_center(p, &g, br.center(), c);
                            x = br.right() + 8.0;
                        }
                        let pr = Rect::from_min_size(pos2(x, ly - 11.0), vec2(128.0, 22.0));
                        w::shop_pill_at(ui, p, pr, &r.rec.shop_name, w::shop_color(&r.rec.shop_color));
                        x = pr.right() + 8.0;
                        if let Some(d) = &r.detail {
                            let g = w::trunc(ui, d, font(size::XS, 400), k.text_tertiary, (left + width - 8.0 - x).max(10.0));
                            w::put_left(p, &g, x, ly, k.text_tertiary);
                        }
                        let ty = rr.top() + 8.0 + time_h + line_h + 4.0;
                        let tw = text_g.size().x;
                        p.galley(pos2(main_x, ty), text_g.clone(), k.text_secondary);
                        if r.more > 0 {
                            let mg = w::text(ui, &format!(" +{}", r.more), font(size::XS, 400), k.text_tertiary);
                            let last_row_y = ty + text_g.size().y - w::SNUG / 2.0;
                            let lx = main_x + text_g.rows.last().map_or(tw, |row| row.rect().right());
                            w::put_left(p, &mg, lx, last_row_y, k.text_tertiary);
                        }
                    }
                });
            },
            None,
        );
        out.close
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

enum EntryAct {
    ToggleShop(Rect),
    Resolve,
    Reopen,
    StartEdit(usize),
    CancelEdit,
    SaveEdit(usize),
    DeleteEntry(usize),
    Add,
}

enum ShopAct {
    Add,
    Colors(i64, Rect),
    StartRename(i64, String),
    Rename(i64, String, String),
    Delete(i64, String, i64),
}
