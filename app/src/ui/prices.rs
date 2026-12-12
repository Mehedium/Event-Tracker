//! Price list (the web portal's `price_list`): a flat list with search and brand / type
//! filters, or a grid of glass tiles (brands or types, then their products). Prices change in
//! place: click a price (or press Enter on a row), type, Enter saves and Tab moves to the next
//! row. Adds, edits, price changes and deletes show at once and offer Undo.

use std::collections::{HashMap, HashSet};

use egui::{pos2, vec2, Align, Context, Id, Key, Layout, Modifiers, Rect, Sense, Stroke, Ui};

use super::dialogs::{field_error, field_label};
use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase};
use super::paint::{self, Glass};
use super::portal_ui::{ago, money, PThen};
use super::theme::{self, font, num, size, t};
use super::widgets::{self as w, Btn, Input, Kind, TbBtn};
use super::{App, DialogKind};
use crate::portal::model::{stored_brand, GENERIC};
use crate::portal::{PCmd, PWrite, PriceItem};

const ROW_H: f32 = 46.0;
const HEAD_H: f32 = 32.0;
/// Smallest tile side; tiles grow to fill the row.
const TILE: f32 = 138.0;
const GAP: f32 = 12.0;
/// A price while prices are hidden.
const HIDDEN: &str = "••••";
const SORTS: [&str; 4] = ["Brand A–Z", "Price: low to high", "Price: high to low", "Recently updated"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlMenu {
    Brand,
    Type,
    Sort,
}

// ── A searchable list of names (brands or types) ────────────────────────────

pub enum NamePick {
    Name(String),
    New(String),
    All,
}

pub struct NameList {
    id: Id,
    q: String,
    active: usize,
    scroll: bool,
    focus: bool,
}

impl Default for NameList {
    fn default() -> Self {
        NameList::new("namelist")
    }
}

impl NameList {
    pub fn new(salt: &str) -> NameList {
        NameList { id: Id::unique(salt), q: String::new(), active: 0, scroll: false, focus: true }
    }

    /// `names`: (name, how many prices use it). `all`: a first "All …" option.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, names: &[(String, usize)], selected: Option<&str>, all: Option<&str>, create: bool, placeholder: &str, max_h: f32) -> Option<NamePick> {
        let k = t();
        let width = ui.available_width();
        let needle = self.q.trim().to_lowercase();
        enum Opt<'a> {
            All(&'a str),
            Name(&'a str, usize),
            New(String),
        }
        let mut opts: Vec<Opt> = Vec::new();
        if let Some(a) = all.filter(|_| needle.is_empty()) {
            opts.push(Opt::All(a));
        }
        for (n, c) in names {
            if needle.is_empty() || n.to_lowercase().contains(&needle) {
                opts.push(Opt::Name(n, *c));
            }
        }
        if create && !needle.is_empty() && !names.iter().any(|(n, _)| n.to_lowercase() == needle) {
            opts.push(Opt::New(self.q.trim().to_string()));
        }
        let to_pick = |o: &Opt| match o {
            Opt::All(_) => NamePick::All,
            Opt::Name(n, _) => NamePick::Name(n.to_string()),
            Opt::New(n) => NamePick::New(n.clone()),
        };
        let search_id = self.id.with("q");
        w::take_focus(ui, &mut self.focus, search_id);
        let focused = ui.memory(|m| m.has_focus(search_id));
        let mut pick = None;
        if focused && !opts.is_empty() {
            let (down, up, enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter)));
            if down {
                self.active = (self.active + 1).min(opts.len() - 1);
                self.scroll = true;
            }
            if up {
                self.active = self.active.saturating_sub(1);
                self.scroll = true;
            }
            if enter {
                pick = opts.get(self.active.min(opts.len() - 1)).map(to_pick);
            }
        } else if focused {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let (sr, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let before = self.q.clone();
        Input::new(search_id, &mut self.q).placeholder(placeholder).icon(Icon::Search).show_at(ui, sr);
        if self.q != before {
            self.active = 0;
            self.scroll = true;
        }
        ui.add_space(4.0);
        if opts.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
            let g = w::text(ui, "No matches", font(size::SM, 400), k.text_tertiary);
            w::put_left(ui.painter(), &g, r.left() + 8.0, r.center().y, k.text_tertiary);
            return pick;
        }
        self.active = self.active.min(opts.len() - 1);
        let list_h = (opts.len() as f32 * 29.0 - 1.0).min(max_h);
        let scroll = std::mem::take(&mut self.scroll);
        let mut hovered = None;
        let sel = selected.map(str::to_lowercase);
        egui::ScrollArea::vertical().id_salt(self.id.with("opts")).max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            for (i, o) in opts.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                if resp.hovered() && ui.input(|inp| inp.pointer.delta() != egui::Vec2::ZERO) {
                    hovered = Some(i);
                }
                if scroll && i == self.active {
                    ui.scroll_to_rect(r, None);
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let a = w::anim(ui, self.id.with(("h", i)), i == self.active, w::T_FAST);
                w::fill(ui.painter(), r, 6.0, theme::fade(k.menu_hover, a));
                let p = ui.painter();
                let x = r.left() + 8.0;
                match o {
                    Opt::All(label) => {
                        let fg = if sel.is_none() { k.accent } else { k.text_primary };
                        let g = w::text(ui, label, font(size::BASE, 400), fg);
                        w::put_left(p, &g, x, r.center().y, fg);
                    }
                    Opt::Name(n, c) => {
                        let fg = if sel.as_deref() == Some(n.to_lowercase().as_str()) { k.accent } else { k.text_primary };
                        let cnt = w::text(ui, &c.to_string(), num(size::XS, 400), k.text_tertiary);
                        let cx = r.right() - 8.0 - cnt.size().x;
                        w::put_left(p, &cnt, cx, r.center().y, k.text_tertiary);
                        let g = w::trunc(ui, n, font(size::BASE, 400), fg, cx - 10.0 - x);
                        w::put_left(p, &g, x, r.center().y, fg);
                    }
                    Opt::New(n) => {
                        w::icon(p, pos2(x + 7.0, r.center().y), 14.0, Icon::Plus, k.text_secondary);
                        let g = w::trunc(ui, &format!("Add “{n}”"), font(size::BASE, 400), k.text_primary, r.right() - 8.0 - x - 24.0);
                        w::put_left(p, &g, x + 24.0, r.center().y, k.text_primary);
                    }
                }
                if resp.clicked() {
                    pick = Some(to_pick(o));
                }
            }
        });
        if let Some(h) = hovered {
            self.active = h;
        }
        pick
    }
}

// ── State ───────────────────────────────────────────────────────────────────

#[derive(Default)]
pub struct PriceEditor {
    /// None = a new price.
    pub id: Option<String>,
    pub base: String,
    pub brand: String,
    pub typ: String,
    pub model: String,
    pub price: String,
    pub notes: String,
    pub before: Option<PriceItem>,
    /// The open brand (true) or type picker: opened at, anchor.
    pub picker: Option<(bool, f64, Rect)>,
    pub list: NameList,
    pub focus_model: bool,
    pub missing_model: bool,
    pub bad_price: bool,
    /// A new price walks through the empty pickers first: brand, then type, then the model.
    pub auto: bool,
}

#[derive(Default)]
pub struct CatalogUi {
    /// Types tab (else brands).
    pub tab: usize,
    pub name: String,
    pub focus_name: bool,
    /// Old name, the name being typed.
    pub renaming: Option<(String, String)>,
    pub focus_rename: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct PricesUi {
    pub q: String,
    pub focus_search: bool,
    pub brand: Option<String>,
    pub typ: Option<String>,
    sort: usize,
    menu: Option<(PlMenu, f64, Rect)>,
    names: NameList,
    /// The grid groups by type (else by brand).
    grid_types: usize,
    highlighted: Option<String>,
    scroll_to: bool,
    /// The price edited in place: id, typed text, focus it, bad input.
    inline: Option<(String, String, bool, bool)>,
    /// A grid tile's price popover: id, typed text, opened at, anchor, bad input.
    quick: Option<(String, String, f64, Rect, bool)>,
    /// Deleted here, not yet confirmed.
    pub hidden: HashSet<String>,
    /// Price changed here, until the model agrees.
    pub overrides: HashMap<String, i64>,
    pub fresh: HashMap<String, f64>,
    pub saving: bool,
    pub last_write: Option<PWrite>,
    pub ed: PriceEditor,
    pub cat: CatalogUi,
    /// When the grid last changed level (tiles cascade in).
    grid_since: f64,
    /// Prices are hidden on the page (the eye button); shown at every start.
    pub conceal: bool,
    /// Where the search box is this frame (the floating search button lands on it).
    pub search_rect: Option<Rect>,
}

impl PricesUi {
    /// Screenshot runs: set up a state (`grid=0|1`, `group=<name>`, `types`, `inline`,
    /// `quick`, `pdialog=new|edit|catalog`, `q=<text>`, `conceal=0|1`).
    pub fn shot(app: &mut App, ctx: &Context, k: &str, v: &str) {
        let now = ctx.input(|i| i.time);
        match k {
            "grid" => app.settings.price_grid = v == "1",
            "group" => app.pl.brand = Some(v.to_string()),
            "types" => app.pl.grid_types = 1,
            "conceal" => app.pl.conceal = v == "1",
            "q" => app.pl.q = v.replace('+', " "),
            "inline" => {
                if let Some(p) = app.pl_view().first().map(|&i| app.pm.prices[i].clone()) {
                    app.pl.highlighted = Some(p.id.clone());
                    app.start_inline(&p);
                }
            }
            "quick" => {
                if let Some(p) = app.pl_view().first().map(|&i| app.pm.prices[i].clone()) {
                    let r = Rect::from_min_size(pos2(20.0, 160.0), vec2(150.0, 150.0));
                    app.pl.quick = Some((p.id.clone(), app.pl_edit_text(&p), now, r, false));
                }
            }
            "pdialog" => match v {
                "edit" => {
                    let p = app.pl_view().first().map(|&i| app.pm.prices[i].clone());
                    app.open_price(ctx, p.as_ref());
                }
                "catalog" => {
                    app.pl.cat = CatalogUi { focus_name: true, ..Default::default() };
                    app.open(ctx, DialogKind::Catalog);
                }
                _ => app.open_price(ctx, None),
            },
            _ => {}
        }
    }

    /// Closes an open menu, picker or in-place edit; whether one was open.
    pub fn close_menu(&mut self) -> bool {
        self.ed.auto = false;
        self.menu.take().is_some() || self.ed.picker.take().is_some() || self.quick.take().is_some() || self.inline.take().is_some()
    }
}

/// "12,500" / "12500" / " 12 500 " → 12500 (whole Tk, not negative).
pub fn parse_price(s: &str) -> Option<i64> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',' && *c != '৳').collect();
    let v: f64 = clean.parse().ok()?;
    (v.is_finite() && v >= 0.0).then(|| v.round() as i64)
}

enum Act {
    Highlight(String),
    Edit(PriceItem),
    Inline(PriceItem),
    Delete(PriceItem),
    Commit(PriceItem, String, isize),
    Group(String),
    Quick(PriceItem, Rect),
}

impl App {
    fn pl_price(&self, p: &PriceItem) -> i64 {
        self.pl.overrides.get(&p.id).copied().unwrap_or(p.price)
    }

    /// What a price field starts with: the price, or nothing while prices are hidden.
    fn pl_edit_text(&self, p: &PriceItem) -> String {
        if self.pl.conceal {
            String::new()
        } else {
            self.pl_price(p).to_string()
        }
    }

    /// A typed price; blank while prices are hidden keeps the price as it is.
    fn pl_typed(&self, p: &PriceItem, text: &str) -> Option<i64> {
        if self.pl.conceal && text.trim().is_empty() {
            Some(self.pl_price(p))
        } else {
            parse_price(text)
        }
    }

    /// Indexes into `pm.prices` after search, filters and sort.
    fn pl_view(&self) -> Vec<usize> {
        // A search looks through every price, whatever brand or type is picked. A word that is a
        // number ("12,500", "৳12500") also matches the price as it stands now.
        let words: Vec<(String, Option<String>)> = self
            .pl
            .q
            .to_lowercase()
            .split_whitespace()
            .map(|w| {
                let digits: String = w.chars().filter(|c| !matches!(c, ',' | '৳' | '.')).collect();
                let num = (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits);
                (w.to_owned(), num)
            })
            .collect();
        let searching = !words.is_empty();
        let eq = |a: &str, b: &Option<String>| searching || b.as_deref().is_none_or(|b| a.eq_ignore_ascii_case(b));
        let mut v: Vec<usize> = (0..self.pm.prices.len())
            .filter(|&i| {
                let p = &self.pm.prices[i];
                let price = self.pl_price(p).to_string();
                !self.pl.hidden.contains(&p.id)
                    && words.iter().all(|(w, num)| p.hay.contains(w.as_str()) || num.as_ref().is_some_and(|n| price.contains(n.as_str()) || p.hay.contains(n.as_str())))
                    && eq(&p.brand, &self.pl.brand)
                    && eq(&p.typ, &self.pl.typ)
            })
            .collect();
        let pr = |i: &usize| self.pl_price(&self.pm.prices[*i]);
        match self.pl.sort {
            1 => v.sort_by_key(pr),
            2 => v.sort_by_key(|i| std::cmp::Reverse(pr(i))),
            3 => v.sort_by(|a, b| self.pm.prices[*b].updated_at.cmp(&self.pm.prices[*a].updated_at)),
            _ => {}
        }
        v
    }

    /// Brand or type names with their price counts: the shared list, plus any name a price
    /// uses that the list lacks, sorted.
    fn pl_names(&self, types: bool) -> Vec<(String, usize)> {
        let list = if types { &self.pm.price_types } else { &self.pm.price_brands };
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for n in list {
            counts.entry(n.to_lowercase()).or_insert((n.clone(), 0));
        }
        if !types {
            // Generic (no brand) is always a brand, like on the web.
            counts.entry(GENERIC.to_lowercase()).or_insert((GENERIC.to_string(), 0));
        }
        for p in self.pm.prices.iter().filter(|p| !self.pl.hidden.contains(&p.id)) {
            let n = if types { &p.typ } else { &p.brand };
            if n.is_empty() {
                continue;
            }
            counts.entry(n.to_lowercase()).or_insert((n.clone(), 0)).1 += 1;
        }
        let mut v: Vec<(String, usize)> = counts.into_values().collect();
        v.sort_by_key(|(n, _)| n.to_lowercase());
        v
    }

    pub(super) fn prices_page(&mut self, ui: &mut Ui, panel: Rect) {
        if self.portal_signed_out(ui, panel) {
            return;
        }
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let narrow = panel.width() < 760.0;
        let grid = self.settings.price_grid;

        // ── Control row: search, brand, type, sort · manage, view, add, refresh ──
        let cy = panel.top() + 12.0 + 15.0;
        let rr = Rect::from_min_size(pos2(panel.right() - 12.0 - 30.0, cy - 15.0), vec2(30.0, 30.0));
        self.refresh_btn(ui, rr);
        let add = Btn::new(if narrow { "" } else { "Add price" }).icon(Icon::Plus, 15.0).kind(Kind::Primary);
        let aw = if narrow { 30.0 } else { add.measure(ui) };
        let ar = Rect::from_min_size(pos2(rr.left() - 8.0 - aw, cy - 15.0), vec2(aw, 30.0));
        let a = add.width(aw).id("pl-add").show_at(ui, ar);
        w::tip(&a, "Add price", Some("Ctrl N"));
        if a.clicked() {
            self.open_price(&ctx, None);
        }
        let (vhit, vr) = icon_tabs(ui, Id::unique("pl-view"), ar.left() - 8.0, cy, &[(Icon::List, "List"), (Icon::Grid, "Grid")], grid as usize);
        if let Some(i) = vhit {
            if (i == 1) != grid {
                self.settings.price_grid = i == 1;
                self.save_settings();
                self.pl.grid_since = now;
                self.pl.inline = None;
            }
        }
        let er = Rect::from_min_size(pos2(vr.left() - 6.0 - 30.0, cy - 15.0), vec2(30.0, 30.0));
        let eye = TbBtn::new(if self.pl.conceal { Icon::EyeOff } else { Icon::Eye }).size(30.0, 30.0).icon_size(16.0).show_at(ui, er, Id::unique("pl-eye"));
        w::tip(&eye, if self.pl.conceal { "Show prices" } else { "Hide prices" }, Some("Ctrl H"));
        if eye.clicked() || (!self.any_dialog() && !self.any_confirm() && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::H))) {
            self.pl.conceal = !self.pl.conceal;
            self.pl.inline = None;
            self.pl.quick = None;
        }
        let mr = Rect::from_min_size(pos2(er.left() - 6.0 - 30.0, cy - 15.0), vec2(30.0, 30.0));
        let mb = TbBtn::new(Icon::Tag).size(30.0, 30.0).icon_size(16.0).show_at(ui, mr, Id::unique("pl-manage"));
        w::tip(&mb, "Brands & types", None);
        if mb.clicked() {
            self.pl.cat = CatalogUi { focus_name: true, ..Default::default() };
            self.open(&ctx, DialogKind::Catalog);
        }
        let search_right = mr.left() - 8.0;
        let sw = if narrow { search_right - panel.left() - 12.0 } else { 280.0_f32.min(panel.width() * 0.28) };
        let sr = Rect::from_min_size(pos2(panel.left() + 12.0, cy - 15.0), vec2(sw.max(80.0), 30.0));
        let sid = Id::unique("pl-search");
        if std::mem::take(&mut self.pl.focus_search) {
            ctx.memory_mut(|m| m.request_focus(sid));
            // What was searched before is selected, so typing starts a new search.
            w::set_cursor(ui, sid, self.pl.q.chars().count(), true);
        }
        let so = Input::new(sid, &mut self.pl.q).placeholder("Search").icon(Icon::Search).show_at(ui, sr);
        let search_focused = so.resp.has_focus();
        self.pl.search_rect = Some(sr);
        if so.changed {
            self.pl.highlighted = None;
            self.pl.grid_since = now;
        }
        let (fx, fcy) = if narrow { (panel.left() + 12.0, cy + 38.0) } else { (sr.right() + 8.0, cy) };
        let open_m = |m: PlMenu| self.pl.menu.is_some_and(|x| x.0 == m);
        let (brand_open, type_open, sort_open) = (open_m(PlMenu::Brand), open_m(PlMenu::Type), open_m(PlMenu::Sort));
        // A picked brand or type (while no search overrides it) fills its button in the accent,
        // so the group on screen reads at a glance.
        let free = self.pl.q.trim().is_empty();
        let accent = t().accent_solid;
        let b_pill = self.pl.brand.as_deref().filter(|_| free).map(|n| (n, accent));
        let t_pill = self.pl.typ.as_deref().filter(|_| free).map(|n| (n, accent));
        let (b_resp, b_rect) = super::topbar::filter_btn(ui, Id::unique("pl-brand"), fx, fcy, Some(self.pl.brand.as_deref().unwrap_or("All brands")), b_pill, brand_open);
        let (t_resp, t_rect) = super::topbar::filter_btn(ui, Id::unique("pl-type"), b_rect.right() + 6.0, fcy, Some(self.pl.typ.as_deref().unwrap_or("All types")), t_pill, type_open);
        let (s_resp, s_rect) = super::topbar::filter_btn(ui, Id::unique("pl-sort"), t_rect.right() + 6.0, fcy, Some(SORTS[self.pl.sort]), None, sort_open);
        if b_resp.clicked() {
            self.pl.menu = if brand_open { None } else { Some((PlMenu::Brand, now, b_rect)) };
            self.pl.names = NameList::new("pl-brands");
        }
        if t_resp.clicked() {
            self.pl.menu = if type_open { None } else { Some((PlMenu::Type, now, t_rect)) };
            self.pl.names = NameList::new("pl-types");
        }
        if s_resp.clicked() {
            self.pl.menu = if sort_open { None } else { Some((PlMenu::Sort, now, s_rect)) };
        }
        if self.pl.brand.is_some() || self.pl.typ.is_some() || !self.pl.q.is_empty() {
            let b = Btn::new("Reset").sm().kind(Kind::Ghost);
            let bw = b.measure(ui);
            if b.id("pl-reset").show_at(ui, Rect::from_min_size(pos2(s_rect.right() + 6.0, fcy - 13.0), vec2(bw, 26.0))).clicked() {
                self.pl.brand = None;
                self.pl.typ = None;
                self.pl.q.clear();
                self.pl.grid_since = now;
            }
        }
        let top = panel.top() + 54.0 + if narrow { 38.0 } else { 0.0 };
        let body = Rect::from_min_max(pos2(panel.left(), top), panel.max);

        if !self.pm.loaded {
            self.pl_skeleton(ui, body, grid);
            self.pl_menus(&ctx);
            return;
        }
        let view = self.pl_view();

        // Typing anywhere on the page searches.
        let keys_ok = !self.any_dialog() && !self.any_confirm() && self.pl.menu.is_none() && self.pl.quick.is_none() && !ctx.egui_wants_keyboard_input();
        if keys_ok {
            let typed: String = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(s) = e { Some(s.clone()) } else { None }).collect());
            if !typed.trim().is_empty() && !ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt) {
                self.pl.q.push_str(&typed);
                ctx.memory_mut(|m| m.request_focus(sid));
                w::set_cursor(ui, sid, self.pl.q.chars().count(), false);
                self.pl.grid_since = now;
            }
        }
        // Enter in the search box: change the first match's price.
        if search_focused && so.enter && !grid {
            if let Some(&i) = view.first() {
                let p = self.pm.prices[i].clone();
                ctx.memory_mut(|m| m.surrender_focus(sid));
                self.pl.highlighted = Some(p.id.clone());
                self.start_inline(&p);
            }
        } else if search_focused && !grid && ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            ctx.memory_mut(|m| m.surrender_focus(sid));
            self.pl.highlighted = view.first().map(|&i| self.pm.prices[i].id.clone());
        }

        if grid {
            self.pl_grid(ui, body, &view, now);
        } else {
            self.pl_list(ui, body, &view, now, narrow, keys_ok);
        }
        self.pl.fresh.retain(|_, t0| now - *t0 < 1.7);
        self.pl_menus(&ctx);
    }

    fn pl_skeleton(&self, ui: &mut Ui, body: Rect, grid: bool) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        if grid {
            let (cols, side) = tile_layout(body.width() - 24.0);
            for i in 0..(cols * 3) {
                let (c, r) = (i % cols, i / cols);
                let tr = Rect::from_min_size(pos2(body.left() + 12.0 + c as f32 * (side + GAP), body.top() + 50.0 + r as f32 * (side + GAP)), vec2(side, side));
                w::shimmer(&child, tr, 14.0);
            }
            return;
        }
        let rows = ((body.height() - HEAD_H - 4.0) / ROW_H).ceil() as usize;
        for r in 0..rows.min(14) {
            let t0 = body.top() + HEAD_H + 4.0 + r as f32 * ROW_H;
            let cy = t0 + ROW_H / 2.0;
            let wv = 0.45 + 0.35 * ((r * 7 % 5) as f32 / 5.0);
            w::shimmer(&child, Rect::from_min_size(pos2(body.left() + 20.0, cy - 5.0), vec2(80.0, 10.0)), 5.0);
            w::shimmer(&child, Rect::from_min_size(pos2(body.left() + 170.0, cy - 5.0), vec2((body.width() - 600.0).max(60.0) * wv, 10.0)), 5.0);
            w::shimmer(&child, Rect::from_min_size(pos2(body.right() - 300.0, cy - 5.0), vec2(64.0, 10.0)), 5.0);
        }
    }

    fn start_inline(&mut self, p: &PriceItem) {
        self.pl.inline = Some((p.id.clone(), self.pl_edit_text(p), true, false));
    }

    // ── List ──

    fn pl_list(&mut self, ui: &mut Ui, body: Rect, view: &[usize], now: f64, narrow: bool, keys_ok: bool) {
        let ctx = ui.ctx().clone();
        let k = t();
        let pm = self.pm.clone();
        // Columns: Brand | Model (notes below) | Type | Price | Updated | tools.
        let left = body.left() + 12.0;
        let width = body.width() - 24.0;
        // A column the filter already pins (one brand, one type) is left out.
        let searching = !self.pl.q.trim().is_empty();
        let (show_brand, show_type) = (self.pl.brand.is_none() || searching, self.pl.typ.is_none() || searching);
        let wd: [f32; 6] = if narrow {
            let rest = (width - 110.0 - 64.0).max(100.0);
            [0.0, rest, 0.0, 110.0, 0.0, 64.0]
        } else {
            let (bw, tw) = (if show_brand { 140.0 } else { 0.0 }, if show_type { 150.0 } else { 0.0 });
            let rest = (width - bw - tw - 120.0 - 112.0 - 72.0).max(140.0);
            [bw, rest, tw, 120.0, 112.0, 72.0]
        };
        // Sorted by brand, a brand shows once, on the first of its rows.
        let group_brand = self.pl.sort == 0;
        let mut x = [left; 7];
        for i in 0..6 {
            x[i + 1] = x[i] + wd[i];
        }
        let cell = move |i: usize, t0: f32, h: f32| Rect::from_min_max(pos2(x[i], t0), pos2(x[i + 1], t0 + h));
        let head = Rect::from_min_max(body.min, pos2(body.right(), body.top() + HEAD_H));
        let p = ui.painter().clone();
        p.hline(head.left()..=head.right(), head.bottom() - 0.5, Stroke::new(1.0, k.divider));
        let hf = font(size::XS, 600);
        for (i, label, right) in [(0, "Brand", false), (1, "Model", false), (2, "Type", false), (3, "Price", true), (4, "Updated", false)] {
            if wd[i] <= 0.0 {
                continue;
            }
            let c = cell(i, head.top(), HEAD_H);
            let g = w::text(ui, label, hf.clone(), k.text_tertiary);
            if right {
                w::put_left(&p, &g, c.right() - 12.0 - g.size().x, c.center().y, k.text_tertiary);
            } else {
                w::put_left(&p, &g, c.left() + 8.0, c.center().y, k.text_tertiary);
            }
        }
        let list = Rect::from_min_max(pos2(body.left(), head.bottom()), body.max);
        if view.is_empty() {
            let g = w::text(ui, if pm.prices.is_empty() { "No prices yet" } else { "No matches" }, font(size::BASE, 400), k.text_tertiary);
            w::put_center(&p, &g, list.center(), k.text_tertiary);
            return;
        }

        // Keyboard: ↑↓ move, Enter changes the price, E edits, Delete deletes.
        let mut acts: Vec<Act> = Vec::new();
        let editing = self.pl.inline.is_some();
        if keys_ok && !editing {
            let at = self.pl.highlighted.as_ref().and_then(|h| view.iter().position(|&i| &pm.prices[i].id == h));
            let mv = |d: isize| -> Option<String> {
                let i = at.map_or(0, |a| (a as isize + d).clamp(0, view.len() as isize - 1) as usize);
                view.get(i).map(|&j| pm.prices[j].id.clone())
            };
            let pressed = |key: Key| ctx.input(|i| i.key_pressed(key) && !i.modifiers.ctrl && !i.modifiers.alt);
            if pressed(Key::ArrowDown) {
                self.pl.highlighted = mv(if at.is_some() { 1 } else { 0 });
                self.pl.scroll_to = true;
            } else if pressed(Key::ArrowUp) {
                self.pl.highlighted = mv(if at.is_some() { -1 } else { 0 });
                self.pl.scroll_to = true;
            } else if let Some(a) = at {
                let it = pm.prices[view[a]].clone();
                if pressed(Key::Enter) {
                    acts.push(Act::Inline(it));
                } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::E)) {
                    acts.push(Act::Edit(it));
                } else if pressed(Key::Delete) {
                    acts.push(Act::Delete(it));
                }
            }
        }

        let n = view.len();
        let scroll_to = if std::mem::take(&mut self.pl.scroll_to) { self.pl.highlighted.as_ref().and_then(|h| view.iter().position(|&i| &pm.prices[i].id == h)) } else { None };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("pl-body"));
        child.set_clip_rect(list.intersect(ui.clip_rect()));
        let since = self.page_since.max(self.pl.grid_since);
        let reduce = w::reduce_motion();
        let inline = self.pl.inline.clone();
        let conceal = self.pl.conceal;
        let shot_scroll = self.shot_scroll.take();
        let mut inline_text: Option<(String, bool)> = None;
        let this = &*self;
        egui::ScrollArea::vertical().id_salt("pl-scroll").auto_shrink([false, false]).show_viewport(&mut child, |ui, vp| {
            ui.set_height(4.0 + n as f32 * ROW_H + super::fab::CLEARANCE);
            ui.set_width(list.width());
            let origin = ui.max_rect().min;
            if let Some(i) = scroll_to {
                ui.scroll_to_rect(Rect::from_min_size(pos2(origin.x, origin.y + 4.0 + i as f32 * ROW_H), vec2(list.width(), ROW_H)), None);
            }
            if let Some(y) = shot_scroll {
                ui.scroll_to_rect(Rect::from_min_size(pos2(origin.x, origin.y + y), vec2(list.width(), list.height())), Some(Align::TOP));
            }
            let first = (((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize).saturating_sub(2);
            let last = (((vp.bottom() - 4.0) / ROW_H).ceil().max(0.0) as usize + 2).min(n);
            let dx = origin.x - list.left();
            let first_visible = ((vp.top() - 4.0) / ROW_H).floor().max(0.0) as usize;
            // The list's top edge on screen: a group's brand name sticks here (drawn after the rows).
            let top_y = origin.y + vp.top();
            let same_as = |a: usize, b: usize| pm.prices[view[a]].brand.eq_ignore_ascii_case(&pm.prices[view[b]].brand);
            for (vi, &pi) in view.iter().enumerate().take(last).skip(first) {
                let it = &pm.prices[pi];
                let rtop = origin.y + 4.0 + vi as f32 * ROW_H;
                let rr = Rect::from_min_max(pos2(origin.x + 8.0, rtop), pos2(origin.x + list.width() - 8.0, rtop + ROW_H));
                let (mut alpha, mut dy) = (1.0, 0.0);
                if !reduce {
                    let j = vi.saturating_sub(first_visible).min(14) as f64;
                    let tt = ((now - since - j * 0.035) / 0.5).clamp(0.0, 1.0) as f32;
                    if tt < 1.0 {
                        ui.ctx().request_repaint();
                        alpha = w::smoothstep(0.0, 0.85, tt);
                        dy = 10.0 * (1.0 - w::ease_out(tt));
                    }
                }
                let mut flash = 0.0;
                if let Some(&t0) = this.pl.fresh.get(&it.id) {
                    let a = (now - t0) as f32;
                    flash = 1.0 - w::ease_out((a / 1.6).clamp(0.0, 1.0));
                    if a < 1.6 {
                        ui.ctx().request_repaint();
                    }
                }
                let paint_r = rr.translate(vec2(0.0, dy));
                let resp = ui.interact(rr, Id::unique(("pl-row", &it.id)), Sense::click());
                let hovered = resp.hovered() || resp.contains_pointer();
                let hl = this.pl.highlighted.as_deref() == Some(it.id.as_str());
                let mut pt = ui.painter().clone();
                pt.multiply_opacity(alpha * if it.pending { 0.7 } else { 1.0 });
                if hl {
                    w::fill(&pt, paint_r, 8.0, k.state_selected);
                    w::ring(&pt, paint_r, 8.0, 1.0, k.state_selected_border);
                } else if hovered {
                    w::fill(&pt, paint_r, 8.0, k.state_hover);
                }
                if flash > 0.0 {
                    w::fill(&pt, paint_r, 8.0, k.accent_a(0.14 * flash));
                }
                if vi > 0 && !hovered && !hl {
                    // Within a brand group the line starts after the brand column.
                    let inset = if group_brand && wd[0] > 0.0 && pm.prices[view[vi - 1]].brand.eq_ignore_ascii_case(&it.brand) { wd[0] } else { 12.0 };
                    pt.hline((rr.left() + inset)..=(rr.right() - 12.0), rtop + 0.5, Stroke::new(1.0, k.divider));
                }
                if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                    acts.push(Act::Highlight(it.id.clone()));
                }
                if resp.double_clicked() {
                    acts.push(Act::Edit(it.clone()));
                }
                let cy = paint_r.center().y;
                let ct = paint_r.top();
                let c = |i: usize| cell(i, ct, ROW_H).translate(vec2(dx, 0.0));
                // Brand.
                let same_brand = group_brand && vi > 0 && same_as(vi - 1, vi);
                // A group's first row scrolled past the top hands its name to the sticky label.
                let stuck = group_brand && rtop < top_y - 0.5;
                if wd[0] > 0.0 && !same_brand && !stuck {
                    let g = w::trunc(ui, &it.brand, font(size::BASE, 600), k.text_primary, c(0).width() - 16.0);
                    w::put_left(&pt, &g, c(0).left() + 8.0, cy, k.text_primary);
                }
                // Model over its notes (narrow: brand · type underneath).
                let mc = c(1);
                // A brand or type the filter pins isn't repeated on every row.
                let sub = if narrow {
                    [if show_brand { it.brand.as_str() } else { "" }, if show_type { it.typ.as_str() } else { "" }, it.notes.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
                } else {
                    crate::format::one_line(&it.notes)
                };
                let gm = w::trunc(ui, &it.model, font(size::BASE, 500), k.text_primary, mc.width() - 16.0);
                let mut cut = gm.elided;
                if sub.is_empty() {
                    w::put_left(&pt, &gm, mc.left() + 8.0, cy, k.text_primary);
                } else {
                    pt.galley(pos2(mc.left() + 8.0, (cy - 16.0).round()), gm, k.text_primary);
                    let gs = w::trunc(ui, &sub, font(size::XS, 400), k.text_tertiary, mc.width() - 16.0);
                    cut |= gs.elided;
                    pt.galley(pos2(mc.left() + 8.0, (cy + 1.5).round()), gs, k.text_tertiary);
                }
                if cut {
                    let tr = ui.interact(mc, Id::unique(("pl-model", &it.id)), Sense::hover());
                    let full = if sub.is_empty() { it.model.clone() } else { format!("{}\n{}", it.model, sub) };
                    w::tip(&tr, &full, None);
                }
                // Type.
                if wd[2] > 0.0 {
                    let g = w::trunc(ui, &it.typ, font(size::BASE, 400), k.text_secondary, c(2).width() - 16.0);
                    w::put_left(&pt, &g, c(2).left() + 8.0, cy, k.text_secondary);
                }
                // Price: click to change it here.
                let pc = c(3);
                let price = this.pl_price(it);
                let editing_this = inline.as_ref().is_some_and(|e| e.0 == it.id);
                if editing_this {
                    let (_, text, focus, bad) = inline.clone().unwrap_or_default();
                    let mut text = text;
                    // One box holds the field and its buttons: Save, Edit, Delete. It spans the
                    // price, updated and tools columns, which it covers while open.
                    let ir = Rect::from_min_max(pos2(pc.left() + 4.0, cy - 16.0), pos2(c(5).right() - 4.0, cy + 16.0));
                    const BTN: f32 = 26.0;
                    let trail = 3.0 * BTN + 2.0 * 2.0 + 6.0;
                    let iid = Id::unique("pl-inline");
                    if focus {
                        ui.memory_mut(|m| m.request_focus(iid));
                        w::set_cursor(ui, iid, text.chars().count(), true);
                    }
                    let has = ui.memory(|m| m.has_focus(iid));
                    // Tab / Shift+Tab: save and move to the next / previous row.
                    let (tab, back) = if has {
                        ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::Tab), i.consume_key(Modifiers::SHIFT, Key::Tab)))
                    } else {
                        (false, false)
                    };
                    let (down, up) = if has { ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp))) } else { (false, false) };
                    let o = Input::new(iid, &mut text).placeholder(if conceal { "New price" } else { "" }).invalid(bad).trail(trail).show_at(ui, ir);
                    let br = |i: usize| Rect::from_min_size(pos2(ir.right() - 3.0 - (3 - i) as f32 * BTN - (2 - i) as f32 * 2.0, ir.center().y - BTN / 2.0), vec2(BTN, BTN));
                    // A hairline between the field and its buttons; Save carries a faint accent.
                    let dx0 = br(0).left() - 4.0;
                    ui.painter().vline(dx0, (ir.top() + 7.0)..=(ir.bottom() - 7.0), Stroke::new(1.0, k.divider));
                    w::fill(ui.painter(), br(0), 6.0, k.accent_a(0.10));
                    let sb = TbBtn::new(Icon::Check).size(BTN, BTN).radius(6.0).icon_size(15.0).color(k.accent).show_at(ui, br(0), Id::unique(("pl-in-save", &it.id)));
                    w::tip(&sb, "Save", Some("Enter"));
                    let eb = TbBtn::new(Icon::Pencil).size(BTN, BTN).radius(6.0).icon_size(14.0).show_at(ui, br(1), Id::unique(("pl-in-ed", &it.id)));
                    w::tip(&eb, "Edit", None);
                    let db = TbBtn::new(Icon::Trash).size(BTN, BTN).radius(6.0).icon_size(14.0).danger().show_at(ui, br(2), Id::unique(("pl-in-del", &it.id)));
                    w::tip(&db, "Delete", None);
                    // A click inside the box (its buttons included) doesn't count as leaving it.
                    let in_box = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| ir.contains(p));
                    let step = if tab || down {
                        Some(1)
                    } else if back || up {
                        Some(-1)
                    } else if o.enter || sb.clicked() || (o.resp.lost_focus() && !focus && !in_box) {
                        Some(0)
                    } else {
                        None
                    };
                    if eb.clicked() {
                        acts.push(Act::Edit(it.clone()));
                    } else if db.clicked() {
                        acts.push(Act::Delete(it.clone()));
                    } else if let Some(s) = step {
                        acts.push(Act::Commit(it.clone(), text.clone(), s));
                    } else if o.resp.lost_focus() && in_box {
                        // Pressed in the box but not on a button: keep typing.
                        ui.memory_mut(|m| m.request_focus(iid));
                    }
                    inline_text = Some((text, false));
                } else {
                    let g = if conceal { w::text(ui, HIDDEN, num(size::BASE, 600), k.text_tertiary) } else { w::text(ui, &money(price as f64), num(size::BASE, 600), k.text_primary) };
                    let gr = Rect::from_min_size(pos2(pc.right() - 12.0 - g.size().x, cy - g.size().y / 2.0), g.size()).expand2(vec2(8.0, 5.0));
                    let presp = ui.interact(gr, Id::unique(("pl-price", &it.id)), Sense::click());
                    let ph = w::anim(ui, presp.id.with("h"), presp.hovered(), w::T_FAST);
                    if ph > 0.0 {
                        w::fill(&pt, gr, 6.0, theme::fade(k.state_hover, ph * 1.6));
                        w::ring(&pt, gr, 6.0, 1.0, theme::fade(k.input_border, ph));
                    }
                    w::put_left(&pt, &g, pc.right() - 12.0 - g.size().x, cy, if conceal { k.text_tertiary } else { k.text_primary });
                    w::tip(&presp, "Change price", Some("Enter"));
                    if presp.clicked() {
                        acts.push(Act::Inline(it.clone()));
                    }
                }
                // Updated (covered by the price box while it is open).
                if wd[4] > 0.0 && !editing_this {
                    if let Some(ms) = it.updated_millis() {
                        let g = w::text(ui, &ago(ms), font(size::SM, 400), k.text_tertiary);
                        w::put_left(&pt, &g, c(4).left() + 8.0, cy, k.text_tertiary);
                    }
                }
                // Hover tools (inside the price box while it is open).
                let tc = c(5);
                let op = w::anim(ui, Id::unique(("pl-tools", &it.id)), (hovered || hl) && !editing_this, w::T_FAST) * alpha;
                if editing_this {
                    continue;
                }
                let dr = Rect::from_min_size(pos2(tc.right() - 8.0 - 28.0, cy - 14.0), vec2(28.0, 28.0));
                let er = dr.translate(vec2(-30.0, 0.0));
                let eb = TbBtn::new(Icon::Pencil).size(28.0, 28.0).radius(7.0).icon_size(14.0).show_faded(ui, er, Id::unique(("pl-ed", &it.id)), op);
                w::tip(&eb, "Edit", Some("E"));
                let db = TbBtn::new(Icon::Trash).size(28.0, 28.0).radius(7.0).icon_size(14.0).danger().show_faded(ui, dr, Id::unique(("pl-del", &it.id)), op);
                w::tip(&db, "Delete", Some("Del"));
                if eb.clicked() {
                    acts.push(Act::Edit(it.clone()));
                }
                if db.clicked() {
                    acts.push(Act::Delete(it.clone()));
                }
            }
            // Sticky brand: the name of the group at the top stays pinned to the top edge while
            // its rows scroll under it, until the next group's first row pushes it up.
            if group_brand && wd[0] > 0.0 && n > 0 {
                let ti = first_visible.min(n - 1);
                let mut s = ti;
                while s > 0 && same_as(s - 1, s) {
                    s -= 1;
                }
                if origin.y + 4.0 + s as f32 * ROW_H < top_y - 0.5 {
                    let mut e = ti + 1;
                    while e < n && same_as(e - 1, e) {
                        e += 1;
                    }
                    let next_top = origin.y + 4.0 + e as f32 * ROW_H;
                    let cy = (top_y + ROW_H / 2.0).min(next_top - ROW_H / 2.0);
                    let bc = cell(0, cy - ROW_H / 2.0, ROW_H).translate(vec2(dx, 0.0));
                    let g = w::trunc(ui, &pm.prices[view[ti]].brand, font(size::BASE, 600), k.text_primary, bc.width() - 16.0);
                    w::put_left(ui.painter(), &g, bc.left() + 8.0, cy, k.text_primary);
                }
            }
        });
        if let (Some((text, _)), Some(e)) = (inline_text, self.pl.inline.as_mut()) {
            e.1 = text;
            e.2 = false;
        }
        self.pl_acts(&ctx, acts, view);
    }

    fn pl_acts(&mut self, ctx: &Context, acts: Vec<Act>, view: &[usize]) {
        let now = ctx.input(|i| i.time);
        for a in acts {
            match a {
                Act::Highlight(id) => {
                    self.pl.highlighted = Some(id);
                }
                Act::Edit(p) => {
                    self.pl.inline = None;
                    self.open_price(ctx, Some(&p));
                }
                Act::Inline(p) => {
                    self.pl.highlighted = Some(p.id.clone());
                    self.start_inline(&p);
                }
                Act::Delete(p) => {
                    self.pl.inline = None;
                    let label = format!("“{}”", p.model);
                    self.ask(ctx, format!("Delete {label}?"), "Delete", true, super::ConfirmRun::DeletePrice { id: p.id.clone(), label });
                }
                Act::Commit(p, text, step) => {
                    let Some(v) = self.pl_typed(&p, &text) else {
                        if let Some(e) = self.pl.inline.as_mut() {
                            e.3 = true;
                            e.2 = true;
                        }
                        continue;
                    };
                    let prev = self.pl_price(&p);
                    if v != prev {
                        self.pl_set_price(&p, v, prev);
                    }
                    self.pl.inline = None;
                    if step != 0 {
                        let at = view.iter().position(|&i| self.pm.prices[i].id == p.id);
                        if let Some(next) = at.and_then(|a| a.checked_add_signed(step)).and_then(|j| view.get(j)) {
                            let it = self.pm.prices[*next].clone();
                            self.pl.highlighted = Some(it.id.clone());
                            self.pl.scroll_to = true;
                            self.start_inline(&it);
                        }
                    }
                }
                Act::Group(name) => {
                    if self.pl.grid_types == 1 {
                        self.pl.typ = Some(name);
                    } else {
                        self.pl.brand = Some(name);
                    }
                    self.pl.grid_since = now;
                }
                Act::Quick(p, anchor) => {
                    self.pl.quick = Some((p.id.clone(), self.pl_edit_text(&p), now, anchor, false));
                }
            }
        }
    }

    pub(super) fn pl_set_price(&mut self, p: &PriceItem, price: i64, prev: i64) {
        self.pl.overrides.insert(p.id.clone(), price);
        let label = format!("“{}”", p.model);
        self.pwrite(PWrite::SetPrice { id: p.id.clone(), price }, PThen::SetPrice { id: p.id.clone(), prev, price, label });
    }

    pub(super) fn pl_delete(&mut self, id: String, label: String) {
        self.pl.hidden.insert(id.clone());
        if self.pl.highlighted.as_deref() == Some(id.as_str()) {
            self.pl.highlighted = None;
        }
        self.pwrite(PWrite::DeletePrice { id }, PThen::DeletePrice { label });
    }

    // ── Grid ──

    fn pl_grid(&mut self, ui: &mut Ui, body: Rect, view: &[usize], now: f64) {
        let ctx = ui.ctx().clone();
        let k = t();
        let pm = self.pm.clone();
        let types = self.pl.grid_types == 1;
        let group = if types { self.pl.typ.clone() } else { self.pl.brand.clone() };
        // Header: Brands | Types, or back to all of them.
        let hy = body.top() + 4.0 + 15.0;
        let searching = !self.pl.q.trim().is_empty();
        match &group {
            _ if searching => {}
            None => {
                let mut sel = self.pl.grid_types;
                let (hit, _) = w::tabs_tips(ui, Id::unique("pl-group"), body.left() + 12.0, hy, &["Brands", "Types"], sel, &[]);
                if let Some(i) = hit {
                    sel = i;
                }
                if sel != self.pl.grid_types {
                    self.pl.grid_types = sel;
                    self.pl.grid_since = now;
                }
            }
            Some(_) => {
                let b = Btn::new(if types { "All types" } else { "All brands" }).icon(Icon::ChevronLeft, 15.0).sm().kind(Kind::Ghost);
                let bw = b.measure(ui);
                let r = b.id("pl-back").show_at(ui, Rect::from_min_size(pos2(body.left() + 8.0, hy - 13.0), vec2(bw, 26.0)));
                w::tip(&r, "Back", Some("Backspace"));
                let back = r.clicked() || (!ctx.egui_wants_keyboard_input() && !self.any_dialog() && ctx.input(|i| i.key_pressed(Key::Backspace)));
                if back {
                    if types {
                        self.pl.typ = None;
                    } else {
                        self.pl.brand = None;
                    }
                    self.pl.grid_since = now;
                }
            }
        }
        let area = Rect::from_min_max(pos2(body.left(), body.top() + if searching { 4.0 } else { 42.0 }), body.max);
        let (cols, side) = tile_layout(area.width() - 24.0);
        let mut acts: Vec<Act> = Vec::new();

        // Level one: a tile per brand (or type) with a match.
        enum Tile {
            Group(String, usize),
            Item(usize),
        }
        // A search shows the matching prices themselves, from every group.
        let tiles: Vec<Tile> = if group.is_none() && !searching {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for &i in view {
                let p = &pm.prices[i];
                let n = if types { &p.typ } else { &p.brand };
                *counts.entry(n.to_lowercase()).or_default() += 1;
            }
            let q = self.pl.q.trim().to_lowercase();
            self.pl_names(types)
                .into_iter()
                .map(|(n, _)| {
                    let c = counts.get(&n.to_lowercase()).copied().unwrap_or(0);
                    (n, c)
                })
                .filter(|(n, c)| *c > 0 || (q.is_empty() && self.pl.brand.is_none() && self.pl.typ.is_none()) || (!q.is_empty() && n.to_lowercase().contains(&q)))
                .map(|(n, c)| Tile::Group(n, c))
                .collect()
        } else {
            view.iter().map(|&i| Tile::Item(i)).collect()
        };
        if tiles.is_empty() {
            let g = w::text(ui, if pm.prices.is_empty() { "No prices yet" } else { "No matches" }, font(size::BASE, 400), k.text_tertiary);
            w::put_center(ui.painter(), &g, area.center(), k.text_tertiary);
            return;
        }
        let rows = tiles.len().div_ceil(cols);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("pl-grid"));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        let since = self.page_since.max(self.pl.grid_since);
        let reduce = w::reduce_motion();
        let quick = self.pl.quick.clone();
        let quick_id = quick.as_ref().map(|q| q.0.clone());
        let mut quick_out: Option<(PriceItem, String, bool, bool, bool, Rect)> = None;
        let salt = (types, group.clone());
        egui::ScrollArea::vertical().id_salt(("pl-grid-scroll", &salt)).auto_shrink([false, false]).show_viewport(&mut child, |ui, vp| {
            ui.set_height(4.0 + rows as f32 * (side + GAP) + super::fab::CLEARANCE);
            ui.set_width(area.width());
            let origin = ui.max_rect().min;
            let first_row = ((vp.top() - 4.0) / (side + GAP)).floor().max(0.0) as usize;
            let last_row = (((vp.bottom() - 4.0) / (side + GAP)).ceil().max(0.0) as usize + 1).min(rows);
            for (ti, tile) in tiles.iter().enumerate().skip(first_row * cols).take((last_row - first_row) * cols) {
                let (c, r) = (ti % cols, ti / cols);
                let tr = Rect::from_min_size(pos2(origin.x + 12.0 + c as f32 * (side + GAP), origin.y + 4.0 + r as f32 * (side + GAP)), vec2(side, side));
                let (mut alpha, mut dy) = (1.0, 0.0);
                if !reduce {
                    let j = (ti - first_row * cols).min(14) as f64;
                    let tt = ((now - since - j * 0.03) / 0.5).clamp(0.0, 1.0) as f32;
                    if tt < 1.0 {
                        ui.ctx().request_repaint();
                        alpha = w::smoothstep(0.0, 0.85, tt);
                        dy = 12.0 * (1.0 - w::ease_out(tt));
                    }
                }
                let key = match tile {
                    Tile::Group(n, _) => format!("g:{n}"),
                    Tile::Item(i) => pm.prices[*i].id.clone(),
                };
                let resp = ui.interact(tr, Id::unique(("pl-tile", &key)), Sense::click());
                let open = matches!(tile, Tile::Item(i) if quick_id.as_deref() == Some(pm.prices[*i].id.as_str()));
                let h = w::anim(ui, resp.id.with("h"), resp.hovered() || open, w::T_FAST);
                let press = w::anim(ui, resp.id.with("p"), resp.is_pointer_button_down_on(), w::T_INSTANT);
                let lifted = tr.translate(vec2(0.0, dy - 2.0 * h)).shrink(press * 1.5);
                let mut pt = ui.painter().clone();
                pt.multiply_opacity(alpha);
                let shapes = paint::glass_shapes(pt.pixels_per_point(), lifted, 14.0, Glass::Tile((h * 255.0) as u8), 1.0);
                pt.add(egui::Shape::Vec(shapes));
                if h > 0.0 {
                    w::fill(&pt, lifted, 14.0, theme::fade(k.state_hover, h));
                }
                if open {
                    w::ring(&pt, lifted, 14.0, 1.5, k.accent_a(0.7));
                }
                let inner = lifted.shrink(14.0);
                match tile {
                    Tile::Group(name, count) => {
                        let muted = *count == 0;
                        let fg = if muted { k.text_tertiary } else { k.text_primary };
                        let g = w::wrapped(ui, name, font(size::LG, 600), fg, inner.width(), 2, None);
                        let cg = w::text(ui, &crate::format::plural(*count, "price", "prices"), num(size::XS, 400), k.text_tertiary);
                        let hgt = g.size().y + 4.0 + cg.size().y;
                        let top = lifted.center().y - hgt / 2.0;
                        pt.galley(pos2((lifted.center().x - g.size().x / 2.0).round(), top.round()), g.clone(), fg);
                        pt.galley(pos2((lifted.center().x - cg.size().x / 2.0).round(), (top + g.size().y + 4.0).round()), cg, k.text_tertiary);
                        if resp.clicked() {
                            acts.push(Act::Group(name.clone()));
                        }
                    }
                    Tile::Item(i) => {
                        let it = &pm.prices[*i];
                        // An open tile turns into its own edit view: the face fades out, the
                        // editor fades in, all inside the square.
                        let e = if reduce { open as u8 as f32 } else { w::anim(ui, resp.id.with("edit"), open, 0.24) };
                        // In sequence, so the two never overlap: the face goes, then the editor comes.
                        let mut face = pt.clone();
                        face.multiply_opacity(1.0 - w::smoothstep(0.0, 0.45, e));
                        if e < 0.45 {
                            let g = w::wrapped(ui, &it.model, font(size::BASE, 600), k.text_primary, inner.width(), 3, None);
                            face.galley(inner.min, g.clone(), k.text_primary);
                            let sub = if searching {
                                [it.brand.as_str(), it.typ.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
                            } else if types {
                                it.brand.clone()
                            } else {
                                it.typ.clone()
                            };
                            let sg = w::trunc(ui, &sub, font(size::XS, 400), k.text_tertiary, inner.width());
                            face.galley(pos2(inner.left(), inner.top() + g.size().y + 3.0), sg, k.text_tertiary);
                            let price = self.pl_price(it);
                            let pg = if self.pl.conceal { w::text(ui, HIDDEN, num(size::LG, 600), k.text_tertiary) } else { w::text(ui, &money(price as f64), num(size::LG, 600), k.text_primary) };
                            face.galley(pos2(inner.left(), inner.bottom() - pg.size().y), pg, k.text_primary);
                            if it.pending {
                                w::icon(&face, pos2(inner.right() - 7.0, inner.bottom() - 9.0), 13.0, Icon::Clock, k.text_tertiary);
                            }
                        }
                        if open {
                            if let Some((_, text, at, _, bad)) = quick.clone() {
                                let mut text = text;
                                let mut eu = ui.new_child(egui::UiBuilder::new().max_rect(lifted).id_salt(("pl-tile-ed", &it.id)));
                                eu.multiply_opacity(w::smoothstep(0.45, 1.0, e) * alpha);
                                // Small tiles (narrow windows) get tighter spacing and an icon Save.
                                let compact = lifted.width() < 128.0;
                                let pad = lifted.shrink(if compact { 9.0 } else { 13.0 });
                                let (bh, fh, gap) = if compact { (24.0, 26.0, 5.0) } else { (26.0, 30.0, 8.0) };
                                let ep = eu.painter().clone();
                                // Model, then brand · type.
                                let gm = w::trunc(&eu, &it.model, font(size::BASE, 600), k.text_primary, pad.width());
                                ep.galley(pad.min, gm.clone(), k.text_primary);
                                let by = pad.bottom() - bh;
                                let fr = Rect::from_min_max(pos2(pad.left(), by - gap - fh), pos2(pad.right(), by - gap));
                                let bt = [it.brand.as_str(), it.typ.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                                let gs = w::trunc(&eu, &bt, font(size::XS, 400), k.text_tertiary, pad.width());
                                let sy = pad.top() + gm.size().y + 1.0;
                                if sy + gs.size().y <= fr.top() - 2.0 {
                                    ep.galley(pos2(pad.left(), sy), gs, k.text_tertiary);
                                }
                                // Buttons along the bottom: Delete, Edit · Save.
                                let db = TbBtn::new(Icon::Trash).size(bh, bh).radius(7.0).icon_size(14.0).danger().show_at(&mut eu, Rect::from_min_size(pos2(pad.left(), by), vec2(bh, bh)), Id::unique(("pl-q-del", &it.id)));
                                w::tip(&db, "Delete", None);
                                let eb = TbBtn::new(Icon::Pencil).size(bh, bh).radius(7.0).icon_size(14.0).show_at(&mut eu, Rect::from_min_size(pos2(pad.left() + bh + 2.0, by), vec2(bh, bh)), Id::unique(("pl-q-ed", &it.id)));
                                w::tip(&eb, "Edit all fields", None);
                                let room = pad.width() - 2.0 * bh - 2.0 - 6.0;
                                let sbtn = Btn::new("Save").sm().kind(Kind::Primary);
                                let sbtn = if sbtn.measure(&eu) <= room { sbtn } else { Btn::new("").icon(Icon::Check, 15.0).sm().kind(Kind::Primary) };
                                let sw = sbtn.measure(&eu).min(room);
                                let sb = sbtn.id(("pl-q-save", &it.id)).show_at(&mut eu, Rect::from_min_size(pos2(pad.right() - sw, by), vec2(sw, bh)));
                                w::tip(&sb, "Save", Some("Enter"));
                                // The price field, between the names and the buttons.
                                let iid = Id::unique("pl-quick-input");
                                if now - at < 0.05 || (now - at < 0.4 && !eu.memory(|m| m.has_focus(iid))) {
                                    eu.memory_mut(|m| m.request_focus(iid));
                                    w::set_cursor(&eu, iid, text.chars().count(), true);
                                }
                                let o = Input::new(iid, &mut text).placeholder(if self.pl.conceal { "New price" } else { "" }).invalid(bad).show_at(&mut eu, fr);
                                quick_out = Some((it.clone(), text, o.enter || sb.clicked(), eb.clicked(), db.clicked(), lifted));
                            }
                        } else if resp.clicked() {
                            acts.push(Act::Quick(it.clone(), lifted));
                        }
                        if resp.secondary_clicked() {
                            acts.push(Act::Edit(it.clone()));
                        }
                    }
                }
            }
        });
        // The open tile: save, edit, delete, or close on a click anywhere outside it.
        if let Some((it, text, save, edit, del, rect)) = quick_out {
            if let Some(q) = self.pl.quick.as_mut() {
                q.1 = text.clone();
            }
            let outside = ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
            if save {
                match self.pl_typed(&it, &text) {
                    Some(v) => {
                        let prev = self.pl_price(&it);
                        if v != prev {
                            self.pl_set_price(&it, v, prev);
                        }
                        self.pl.quick = None;
                    }
                    None => {
                        if let Some(q) = self.pl.quick.as_mut() {
                            q.4 = true;
                        }
                    }
                }
            } else if edit {
                self.pl.quick = None;
                self.open_price(&ctx, Some(&it));
            } else if del {
                self.pl.quick = None;
                let label = format!("“{}”", it.model);
                self.ask(&ctx, format!("Delete {label}?"), "Delete", true, super::ConfirmRun::DeletePrice { id: it.id.clone(), label });
            } else if outside {
                self.pl.quick = None;
            }
        } else if self.pl.quick.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            // The open tile scrolled out of view or left the results.
            let shown = self.pl.quick.as_ref().is_some_and(|q| view.iter().any(|&i| self.pm.prices[i].id == q.0));
            if !shown {
                self.pl.quick = None;
            }
        }
        self.pl_acts(&ctx, acts, view);
    }

    // ── Filter menus ──

    fn pl_menus(&mut self, ctx: &Context) {
        let Some((menu, at, anchor)) = self.pl.menu else { return };
        let k = t();
        let now = ctx.input(|i| i.time);
        match menu {
            PlMenu::Brand | PlMenu::Type => {
                let types = menu == PlMenu::Type;
                let names = self.pl_names(types);
                let cur = if types { self.pl.typ.clone() } else { self.pl.brand.clone() };
                let list = &mut self.pl.names;
                let (all, ph) = if types { ("All types", "Search types") } else { ("All brands", "Search brands") };
                let out = overlay::popover(ctx, Id::unique(("pop-pl-names", types)), anchor, 260.0, at, |ui| list.show(ui, &names, cur.as_deref(), Some(all), false, ph, 320.0));
                if let Some(p) = out.inner {
                    self.pl.menu = None;
                    let v = match p {
                        NamePick::Name(n) | NamePick::New(n) => Some(n),
                        NamePick::All => None,
                    };
                    if types {
                        self.pl.typ = v;
                    } else {
                        self.pl.brand = v;
                    }
                    self.pl.grid_since = now;
                } else if out.dismiss {
                    self.pl.menu = None;
                }
            }
            PlMenu::Sort => {
                let cur = self.pl.sort;
                let mut picked = None;
                let out = overlay::popover(ctx, Id::unique("pop-pl-sort"), anchor, 200.0, at, |ui| {
                    for (i, label) in SORTS.iter().enumerate() {
                        let (r, resp) = w::menu_row(ui, Id::unique(("pl-so", i)), 190.0, false);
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
                    self.pl.sort = i;
                    self.pl.menu = None;
                    self.pl.grid_since = now;
                } else if out.dismiss {
                    self.pl.menu = None;
                }
            }
        }
    }

    // ── Add / edit ──

    pub(super) fn open_price(&mut self, ctx: &Context, p: Option<&PriceItem>) {
        if self.pm.account.is_none() {
            return;
        }
        self.pl.ed = match p {
            Some(p) => PriceEditor {
                id: Some(p.id.clone()),
                base: p.update_time.clone(),
                brand: p.brand.clone(),
                typ: p.typ.clone(),
                model: p.model.clone(),
                price: self.pl_price(p).to_string(),
                notes: p.notes.clone(),
                before: Some(p.clone()),
                focus_model: true,
                ..Default::default()
            },
            // A new price starts in the brand and type being looked at.
            None => PriceEditor { brand: self.pl.brand.clone().unwrap_or_default(), typ: self.pl.typ.clone().unwrap_or_default(), focus_model: true, auto: true, ..Default::default() },
        };
        self.pl.saving = false;
        if p.is_some() {
            self.portal.send(PCmd::Sync { full: false });
        }
        self.open(ctx, DialogKind::Price);
    }

    pub(super) fn price_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let save = std::cell::Cell::new(false);
        let cancel = std::cell::Cell::new(false);
        let saving = self.pl.saving;
        let title = if self.pl.ed.id.is_some() { "Edit price" } else { "Add price" };
        // Same brand and model already listed (another row).
        let dup = {
            let ed = &self.pl.ed;
            let (b, m) = (stored_brand(&ed.brand).to_lowercase(), ed.model.trim().to_lowercase());
            (!m.is_empty()).then(|| self.pm.prices.iter().find(|p| Some(&p.id) != ed.id.as_ref() && !self.pl.hidden.contains(&p.id) && stored_brand(&p.brand).to_lowercase() == b && p.model.to_lowercase() == m)).flatten().map(|p| p.price)
        };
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
        let ed = &mut self.pl.ed;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-price"), width: 480.0, phase, confirm: false, body_height: None, icon: None, title },
            None,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 6.0;
                let now = ui.input(|i| i.time);
                // Brand and type pickers side by side.
                let half = (width - 12.0) / 2.0;
                let (r, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                let g1 = w::text(ui, "Brand", font(size::SM, 500), k.text_secondary);
                ui.painter().galley(r.min, g1, k.text_secondary);
                let g2 = w::text(ui, "Type", font(size::SM, 500), k.text_secondary);
                ui.painter().galley(pos2(r.left() + half + 12.0, r.top()), g2, k.text_secondary);
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let br = Rect::from_min_size(r.min, vec2(half, 30.0));
                let tr = Rect::from_min_max(pos2(r.left() + half + 12.0, r.top()), r.max);
                let (b_open, t_open) = (ed.picker.is_some_and(|p| p.0), ed.picker.is_some_and(|p| !p.0));
                if pick_field(ui, Id::unique("pl-ed-brand"), br, &ed.brand, "Choose brand", b_open).clicked() {
                    ed.picker = if b_open { None } else { Some((true, now, br)) };
                    ed.list = NameList::new("pl-ed-brands");
                }
                if pick_field(ui, Id::unique("pl-ed-type"), tr, &ed.typ, "Choose type", t_open).clicked() {
                    ed.picker = if t_open { None } else { Some((false, now, tr)) };
                    ed.list = NameList::new("pl-ed-types");
                }
                // Once the dialog has settled, open the next empty picker.
                if ed.auto && ed.picker.is_none() && phase.t >= 1.0 && !phase.closing {
                    if ed.brand.trim().is_empty() {
                        ed.picker = Some((true, now, br));
                        ed.list = NameList::new("pl-ed-brands");
                    } else if ed.typ.trim().is_empty() {
                        ed.picker = Some((false, now, tr));
                        ed.list = NameList::new("pl-ed-types");
                    } else {
                        ed.auto = false;
                    }
                }
                let mut enter = false;
                field_label(ui, "Model");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let id = Id::unique("pl-ed-model");
                if ed.picker.is_none() {
                    w::take_focus(ui, &mut ed.focus_model, id);
                }
                let o = Input::new(id, &mut ed.model).placeholder("Model or product name").invalid(ed.missing_model).show_at(ui, r);
                if o.changed {
                    ed.missing_model = false;
                }
                enter |= o.enter;
                if ed.missing_model {
                    field_error(ui, "Write the model first");
                } else if let Some(p) = dup {
                    let g = w::text(ui, &format!("Already listed at {}", money(p as f64)), font(size::XS, 400), k.warning);
                    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
                    ui.painter().galley(r.min, g, k.warning);
                }
                field_label(ui, "Price");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let o = Input::new(Id::unique("pl-ed-price"), &mut ed.price).placeholder("0").invalid(ed.bad_price).show_at(ui, Rect::from_min_size(r.min, vec2(half, 30.0)));
                if o.changed {
                    ed.bad_price = false;
                }
                enter |= o.enter;
                if ed.bad_price {
                    field_error(ui, "Enter a price in whole taka");
                }
                field_label(ui, "Notes");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                enter |= Input::new(Id::unique("pl-ed-notes"), &mut ed.notes).show_at(ui, r).enter;
                if enter {
                    save.set(true);
                }
            },
            Some(&mut footer),
        );
        // The open brand / type picker, above the dialog.
        if let Some((brand, at, anchor)) = self.pl.ed.picker {
            let names = self.pl_names(!brand);
            let cur = if brand { self.pl.ed.brand.clone() } else { self.pl.ed.typ.clone() };
            let list = &mut self.pl.ed.list;
            let ph = if brand { "Search or add a brand" } else { "Search or add a type" };
            let pop = overlay::popover(ctx, Id::unique(("pop-pl-ed", brand)), anchor, anchor.width().max(240.0), at, |ui| list.show(ui, &names, Some(cur.as_str()).filter(|s| !s.is_empty()), None, true, ph, 260.0));
            if let Some(p) = pop.inner {
                let name = match p {
                    NamePick::Name(n) => n,
                    NamePick::New(n) => {
                        self.pl_catalog_add(!brand, n.clone());
                        n
                    }
                    NamePick::All => String::new(),
                };
                if brand {
                    self.pl.ed.brand = name;
                } else {
                    self.pl.ed.typ = name;
                }
                self.pl.ed.picker = None;
                self.pl.ed.focus_model = true;
            } else if pop.dismiss {
                self.pl.ed.picker = None;
                self.pl.ed.auto = false;
            }
        }
        if save.get() && !self.pl.saving && self.pl.ed.picker.is_none() {
            self.save_price();
        }
        out.close || cancel.get()
    }

    fn save_price(&mut self) {
        let ed = &mut self.pl.ed;
        ed.missing_model = ed.model.trim().is_empty();
        let price = parse_price(&ed.price);
        ed.bad_price = price.is_none();
        if ed.missing_model {
            ed.focus_model = true;
        }
        let Some(price) = price.filter(|_| !ed.missing_model) else { return };
        let (brand, typ, model, notes) = (ed.brand.trim().to_string(), ed.typ.trim().to_string(), ed.model.trim().to_string(), ed.notes.trim().to_string());
        let label = format!("“{model}”");
        let (w, id) = match ed.id.clone() {
            Some(id) => (PWrite::UpdatePrice { id: id.clone(), base: ed.base.clone(), brand, typ, model, price, notes }, id),
            None => {
                let id = crate::portal::auto_id();
                (PWrite::CreatePrice { id: id.clone(), brand, typ, model, price, notes }, id)
            }
        };
        let before = ed.before.clone();
        self.pl.saving = true;
        self.pl.last_write = Some(w.clone());
        self.pl.overrides.remove(&id);
        self.pwrite(w, PThen::SavePrice { id, before, label });
    }

    // ── Brands & types ──

    fn pl_catalog_list(&self, types: bool) -> Vec<String> {
        if types {
            self.pm.price_types.clone()
        } else {
            self.pm.price_brands.clone()
        }
    }

    pub(super) fn pl_catalog_add(&mut self, types: bool, name: String) {
        let mut list = self.pl_catalog_list(types);
        if list.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            return;
        }
        let prev = list.clone();
        list.push(name.clone());
        list.sort_by_key(|n| n.to_lowercase());
        let kind = if types { "types" } else { "brands" };
        self.pwrite(
            PWrite::Catalog { kind: kind.into(), list, action: "create".into(), from: String::new(), to: name.clone() },
            PThen::Catalog { title: format!("{} “{name}” added", if types { "Type" } else { "Brand" }), undo: Some(PWrite::Catalog { kind: kind.into(), list: prev, action: "delete".into(), from: name, to: String::new() }) },
        );
    }

    pub(super) fn pl_catalog_remove(&mut self, types: bool, name: String) {
        let prev = self.pl_catalog_list(types);
        let list: Vec<String> = prev.iter().filter(|n| !n.eq_ignore_ascii_case(&name)).cloned().collect();
        let kind = if types { "types" } else { "brands" };
        self.pwrite(
            PWrite::Catalog { kind: kind.into(), list, action: "delete".into(), from: name.clone(), to: String::new() },
            PThen::Catalog { title: format!("{} “{name}” removed", if types { "Type" } else { "Brand" }), undo: Some(PWrite::Catalog { kind: kind.into(), list: prev, action: "create".into(), from: String::new(), to: name }) },
        );
    }

    fn pl_catalog_rename(&mut self, types: bool, from: String, to: String) -> Result<(), String> {
        let to = to.trim().to_string();
        if to.is_empty() || to == from {
            return Ok(());
        }
        let prev = self.pl_catalog_list(types);
        if (!types && to.eq_ignore_ascii_case(GENERIC)) || prev.iter().any(|n| n.eq_ignore_ascii_case(&to) && !n.eq_ignore_ascii_case(&from)) {
            return Err(format!("“{to}” already exists"));
        }
        let mut list: Vec<String> = prev.iter().map(|n| if n.eq_ignore_ascii_case(&from) { to.clone() } else { n.clone() }).collect();
        if !list.iter().any(|n| n == &to) {
            list.push(to.clone());
        }
        list.sort_by_key(|n| n.to_lowercase());
        let kind = if types { "types" } else { "brands" };
        // Filters follow the new name.
        if types && self.pl.typ.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(&from)) {
            self.pl.typ = Some(to.clone());
        }
        if !types && self.pl.brand.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&from)) {
            self.pl.brand = Some(to.clone());
        }
        self.pwrite(
            PWrite::Catalog { kind: kind.into(), list, action: "update".into(), from: from.clone(), to: to.clone() },
            PThen::Catalog { title: format!("Renamed to “{to}”"), undo: Some(PWrite::Catalog { kind: kind.into(), list: prev, action: "update".into(), from: to, to: from }) },
        );
        Ok(())
    }

    pub(super) fn catalog_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let types = self.pl.cat.tab == 1;
        let names = self.pl_names(types);
        let (nb, nt) = (self.pl_names(false).len(), self.pl_names(true).len());
        let screen_h = ctx.content_rect().height();
        enum CAct {
            Add,
            StartRename(String),
            Rename(String),
            Remove(String, usize),
        }
        let mut acts: Vec<CAct> = Vec::new();
        let done = std::cell::Cell::new(false);
        let mut footer = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Btn::new("Done").show(ui).clicked() {
                    done.set(true);
                }
            });
        };
        let st = &mut self.pl.cat;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-catalog"), width: 560.0, phase, confirm: false, body_height: None, icon: Some(Icon::Tag), title: "Brands & types" },
            None,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 6.0;
                let before = st.tab;
                let items = [("Brands", nb), ("Types", nt)];
                ui.horizontal(|ui| w::segmented(ui, Id::unique("cat-tabs"), &items, &mut st.tab));
                if st.tab != before {
                    st.renaming = None;
                    st.error = None;
                    st.name.clear();
                    st.focus_name = true;
                }
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
                let add_btn = Btn::new(if types { "Add type" } else { "Add brand" }).icon(Icon::Plus, 15.0).kind(Kind::Primary).enabled(!st.name.trim().is_empty());
                let bw = add_btn.measure(ui);
                let id = Id::unique("cat-new");
                w::take_focus(ui, &mut st.focus_name, id);
                let o = Input::new(id, &mut st.name).placeholder(if types { "New type" } else { "New brand" }).invalid(st.error.is_some() && st.renaming.is_none()).show_at(ui, Rect::from_min_max(r.min, pos2(r.right() - bw - 8.0, r.bottom())));
                if o.changed {
                    st.error = None;
                }
                if add_btn.id("cat-add").show_at(ui, Rect::from_min_max(pos2(r.right() - bw, r.top()), r.max)).clicked() || (o.enter && !st.name.trim().is_empty()) {
                    acts.push(CAct::Add);
                }
                if let Some(e) = &st.error {
                    field_error(ui, e);
                }
                ui.add_space(6.0);
                let max_h = (screen_h * 0.5).min(440.0);
                egui::ScrollArea::vertical().id_salt(("cat-rows", types)).max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (i, (name, count)) in names.iter().enumerate() {
                        let (rr, resp) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
                        if !ui.is_rect_visible(rr) {
                            continue;
                        }
                        if resp.contains_pointer() {
                            w::fill(ui.painter(), rr, 8.0, k.state_hover);
                        } else if i > 0 {
                            w::divider(ui.painter(), rr.left() + 8.0, rr.right() - 8.0, rr.top() - 0.5);
                        }
                        let cy = rr.center().y;
                        // Generic is the web's "no brand": always there, nothing to rename or remove.
                        if !types && name == GENERIC {
                            let name_r = Rect::from_min_max(pos2(rr.left() + 12.0, cy - 15.0), pos2(rr.right() - 12.0 - 32.0 - 6.0 - 84.0 - 16.0, cy + 15.0));
                            let g = w::trunc(ui, name, font(size::BASE, 600), k.text_primary, name_r.width() - 80.0);
                            w::put_left(ui.painter(), &g, name_r.left(), cy, k.text_primary);
                            let cg = w::text(ui, &crate::format::plural(*count, "price", "prices"), num(size::XS, 400), k.text_tertiary);
                            w::put_left(ui.painter(), &cg, name_r.right() - cg.size().x, cy, k.text_tertiary);
                            continue;
                        }
                        let dr = Rect::from_min_size(pos2(rr.right() - 12.0 - 32.0, cy - 13.0), vec2(32.0, 26.0));
                        let db = Btn::new("").icon(Icon::Trash, 15.0).kind(Kind::Danger).sm().width(32.0).id(("catdel", types, name)).show_at(ui, dr);
                        w::tip(&db, "Remove", None);
                        let renaming = st.renaming.as_ref().is_some_and(|r| &r.0 == name);
                        let edit = Btn::new(if renaming { "Save" } else { "Rename" }).icon(if renaming { Icon::Check } else { Icon::Pencil }, 14.0).sm();
                        let ew = edit.measure(ui).max(84.0);
                        let er = Rect::from_min_size(pos2(dr.left() - 6.0 - ew, cy - 13.0), vec2(ew, 26.0));
                        let eb = edit.width(ew).id(("catren", types, name)).show_at(ui, er);
                        let name_r = Rect::from_min_max(pos2(rr.left() + 12.0, cy - 15.0), pos2(er.left() - 16.0, cy + 15.0));
                        if renaming {
                            let rid = Id::unique(("cat-rename", types, name));
                            let focus = w::take_focus(ui, &mut st.focus_rename, rid);
                            let bad = st.error.is_some();
                            if let Some(d) = st.renaming.as_mut().map(|r| &mut r.1) {
                                if focus {
                                    w::set_cursor(ui, rid, d.chars().count(), true);
                                }
                                let o = Input::new(rid, d).invalid(bad).show_at(ui, name_r);
                                if o.changed {
                                    st.error = None;
                                }
                                if o.enter || (o.resp.lost_focus() && !eb.is_pointer_button_down_on()) {
                                    acts.push(CAct::Rename(name.clone()));
                                }
                            }
                        } else {
                            let g = w::trunc(ui, name, font(size::BASE, 600), k.text_primary, name_r.width() - 80.0);
                            w::put_left(ui.painter(), &g, name_r.left(), cy, k.text_primary);
                            let cg = w::text(ui, &crate::format::plural(*count, "price", "prices"), num(size::XS, 400), k.text_tertiary);
                            w::put_left(ui.painter(), &cg, name_r.right() - cg.size().x, cy, k.text_tertiary);
                        }
                        if eb.clicked() {
                            if renaming {
                                acts.push(CAct::Rename(name.clone()));
                            } else {
                                acts.push(CAct::StartRename(name.clone()));
                            }
                        }
                        if db.clicked() {
                            acts.push(CAct::Remove(name.clone(), *count));
                        }
                    }
                });
            },
            Some(&mut footer),
        );
        for a in acts {
            match a {
                CAct::Add => {
                    let name = self.pl.cat.name.trim().to_string();
                    if names.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                        self.pl.cat.error = Some(format!("“{name}” already exists"));
                    } else if !name.is_empty() {
                        self.pl_catalog_add(types, name);
                        self.pl.cat.name.clear();
                        self.pl.cat.focus_name = true;
                    }
                }
                CAct::StartRename(n) => {
                    self.pl.cat.renaming = Some((n.clone(), n));
                    self.pl.cat.focus_rename = true;
                    self.pl.cat.error = None;
                }
                CAct::Rename(from) => {
                    let to = self.pl.cat.renaming.as_ref().map(|r| r.1.clone()).unwrap_or_default();
                    match self.pl_catalog_rename(types, from, to) {
                        Ok(()) => {
                            self.pl.cat.renaming = None;
                            self.pl.cat.error = None;
                        }
                        Err(e) => {
                            self.pl.cat.error = Some(e);
                            self.pl.cat.focus_rename = true;
                        }
                    }
                }
                CAct::Remove(name, count) => {
                    let what = if types { "type" } else { "brand" };
                    let title = if count > 0 { format!("Remove the {what} “{name}”? {} keep it.", crate::format::plural(count, "price", "prices")) } else { format!("Remove the {what} “{name}”?") };
                    self.ask(ctx, title, "Remove", true, super::ConfirmRun::RemoveCatalog { types, name });
                }
            }
        }
        out.close || done.get()
    }
}

/// Columns and side for square tiles across `width`.
fn tile_layout(width: f32) -> (usize, f32) {
    let min = if width < 600.0 { 104.0 } else { TILE };
    let cols = (((width + GAP) / (min + GAP)).floor() as usize).max(2);
    let side = ((width - GAP * (cols - 1) as f32) / cols as f32).floor();
    (cols, side)
}

/// An input-styled button showing `value` (or a muted `placeholder`) and a chevron.
fn pick_field(ui: &mut Ui, id: Id, rect: Rect, value: &str, placeholder: &str, open: bool) -> egui::Response {
    let k = t();
    let resp = ui.interact(rect, id, Sense::click());
    let f = w::anim(ui, id.with("f"), open, w::T_FAST);
    w::input_box(ui.painter(), rect, f, false);
    let (text, c) = if value.trim().is_empty() { (placeholder, k.text_tertiary) } else { (value, k.text_primary) };
    let g = w::trunc(ui, text, font(size::BASE, 400), c, rect.width() - 40.0);
    w::put_left(ui.painter(), &g, rect.left() + 10.0, rect.center().y, c);
    w::icon(ui.painter(), pos2(rect.right() - 17.0, rect.center().y), 14.0, Icon::ChevronDown, k.text_tertiary);
    w::focus_ring(ui.painter(), &resp, rect, 8.0);
    resp
}

/// A small segmented control of icons (List | Grid), right edge at `right`.
fn icon_tabs(ui: &mut Ui, id: Id, right: f32, cy: f32, items: &[(Icon, &'static str)], selected: usize) -> (Option<usize>, Rect) {
    let k = t();
    let cell = vec2(30.0, 26.0);
    let total = 4.0 + cell.x * items.len() as f32 + 2.0 * (items.len() as f32 - 1.0);
    let rect = Rect::from_min_size(pos2(right - total, cy - 15.0), vec2(total, 30.0));
    let p = ui.painter().clone();
    w::fill(&p, rect, 8.0, k.control_bg);
    w::ring(&p, rect, 8.0, 1.0, k.control_border);
    let cellr = |i: usize| Rect::from_min_size(pos2(rect.left() + 2.0 + i as f32 * (cell.x + 2.0), rect.top() + 2.0), cell);
    let resps: Vec<egui::Response> = (0..items.len()).map(|i| ui.interact(cellr(i), id.with(i), Sense::click())).collect();
    let shown = resps.iter().position(|r| r.clicked()).unwrap_or(selected);
    w::tab_pill(ui, &p, id, rect.left(), cellr(shown));
    let mut hit = None;
    for (i, (icon, tip)) in items.iter().enumerate() {
        let r = cellr(i);
        let resp = &resps[i];
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected == i, *tip));
        let h = w::anim(ui, resp.id.with("h"), resp.hovered(), w::T_FAST);
        let s = w::anim(ui, resp.id.with("s"), shown == i, w::T_BASE);
        let c = theme::lerp(k.text_tertiary, k.text_primary, h.max(s));
        w::icon(&p, r.center(), 15.0, *icon, c);
        w::tip(resp, tip, None);
        w::focus_ring(&p, resp, r, 6.0);
        if resp.clicked() {
            hit = Some(i);
        }
    }
    (hit, rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_parse_like_people_type_them() {
        assert_eq!(parse_price("12,500"), Some(12500));
        assert_eq!(parse_price(" 950 "), Some(950));
        assert_eq!(parse_price("৳ 1 200"), Some(1200));
        assert_eq!(parse_price("99.6"), Some(100));
        assert_eq!(parse_price("-5"), None);
        assert_eq!(parse_price("abc"), None);
    }

    #[test]
    fn tiles_fill_the_row() {
        let (cols, side) = tile_layout(1232.0);
        assert!(cols >= 7);
        assert!(side >= TILE);
        assert!(cols as f32 * side + (cols - 1) as f32 * GAP <= 1232.0);
    }
}
