//! The window: state, the message pump, actions and keyboard shortcuts. Screens and dialogs
//! live in the submodules as `impl App` blocks.
//!
//! Nothing here touches the database or the disk while drawing: the DB thread sends whole
//! `Model`s, file dialogs and the updater run on their own threads, and every result comes
//! back through the one channel drained at the top of each frame.

pub mod data;
mod datetime;
mod dialogs;
mod fab;
mod icons;
mod overlay;
mod paint;
mod portal_ui;
mod prices;
mod sales;
mod settings_dlg;
mod shoplist;
mod shots;
mod table;
pub mod theme;
mod topbar;
pub mod updates;
mod warranty;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use egui::{Context, Key, Modifiers, ViewportCommand};

use crate::db::{DbInfo, Shop};
use crate::settings::{Settings, Theme, WindowState};
use crate::worker::{self, Cmd, Model, Op, Out, Reply, Row};
use crate::{Boot, Msg};
use overlay::{Phase, ToastAction, ToastKind, ToastOpts, Toasts};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Newest,
    Oldest,
    Shop,
}

impl Sort {
    pub const ALL: [(Sort, &'static str); 3] = [(Sort::Newest, "Newest first"), (Sort::Oldest, "Oldest first"), (Sort::Shop, "By shop")];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map(|s| s.1).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialogKind {
    New,
    Entry,
    Shops,
    History,
    Data,
    Updates,
    Settings,
    /// Warranty log: add or edit an item.
    Product,
    /// Price list: add or edit a price.
    Price,
    /// Price list: the brand and type lists.
    Catalog,
    /// Add sale: that date already has a sale.
    SameDay,
    /// A save was refused because the web changed the entry first.
    Conflict,
}

/// The main pages. The two portal pages only exist while the portal is turned on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Events,
    Sales,
    Warranty,
    Prices,
}

impl Page {
    /// In tab order (Ctrl 1, 2, 3…).
    pub const ALL: [Page; 4] = [Page::Events, Page::Sales, Page::Warranty, Page::Prices];

    pub fn label(self) -> &'static str {
        match self {
            Page::Events => "Events",
            Page::Sales => "Add sale",
            Page::Warranty => "Warranty log",
            Page::Prices => "Price list",
        }
    }

    /// The name it's stored under in the settings' hidden list.
    pub fn key(self) -> &'static str {
        match self {
            Page::Events => "events",
            Page::Sales => "sales",
            Page::Warranty => "warranty",
            Page::Prices => "prices",
        }
    }

    /// The page's letter shortcut (with Ctrl). Ctrl + a number picks the tab in that place.
    pub fn letter(self) -> Key {
        match self {
            Page::Events => Key::E,
            Page::Sales => Key::S,
            Page::Warranty => Key::W,
            Page::Prices => Key::P,
        }
    }

    /// The letter shortcut as shown in the tab's tooltip.
    pub fn key_label(self) -> &'static str {
        match self {
            Page::Events => "Ctrl E",
            Page::Sales => "Ctrl S",
            Page::Warranty => "Ctrl W",
            Page::Prices => "Ctrl P",
        }
    }
}

/// A layer that animates in and out (dialogs, the confirm, the selection bar).
#[derive(Clone, Copy)]
struct Life {
    since: f64,
    closing: bool,
    /// When it opened (kept while closing): names its layer, so each opening stacks on top.
    opened: f64,
}

impl Life {
    fn open(now: f64) -> Life {
        Life { since: now, closing: false, opened: now }
    }
    fn close(&self, now: f64) -> Life {
        Life { since: now, closing: true, opened: self.opened }
    }
    fn phase(&self, now: f64, dur: f64) -> Phase {
        let p = ((now - self.since) / dur).clamp(0.0, 1.0) as f32;
        let layer = self.opened.to_bits();
        if self.closing {
            Phase { t: 1.0 - p, closing: true, layer }
        } else {
            Phase { t: p, closing: false, layer }
        }
    }
    fn done(&self, now: f64, dur: f64) -> bool {
        self.closing && now - self.since >= dur
    }
}

pub enum ConfirmRun {
    DeleteEvents(Vec<i64>),
    DeleteShop { id: i64, name: String, had: i64 },
    Move { id: i64, shop: String },
    /// Warranty log: delete an item.
    DeleteProduct { id: String, label: String },
    /// Warranty log: switch an item straight between Sold and Returned.
    SwitchStatus { id: String, status: &'static str, prev: String, label: String },
    /// Price list: delete a price.
    DeletePrice { id: String, label: String },
    /// Price list: remove a brand (or type) from its list.
    RemoveCatalog { types: bool, name: String },
}

struct Confirm {
    title: String,
    label: &'static str,
    danger: bool,
    run: Option<ConfirmRun>,
    life: Life,
}

/// What to do when a DB reply comes back.
enum Then {
    Resolve { id: i64, label: String },
    Reopen { label: String },
    ResolveMany { n: usize },
    Delete { n: usize },
    AddEvent,
    AddEntry,
    EditEntry,
    DeleteEntry { index: usize },
    ChangeShop,
    AddShop,
    UpdateShop { rename: bool },
    DeleteShop { name: String, had: i64 },
    Undo,
    History,
    Export,
    Import,
    Restore,
}

impl Then {
    fn fail_title(&self) -> &'static str {
        match self {
            Then::AddEvent => "Couldn't save",
            Then::AddEntry => "Couldn't add the update",
            Then::EditEntry => "Couldn't save the update",
            Then::DeleteEntry { .. } => "Couldn't delete the update",
            Then::UpdateShop { .. } => "Couldn't save the shop",
            Then::History => "Couldn't load History",
            Then::Export => "Couldn't save the file",
            Then::Import => "Couldn't import",
            Then::Restore => "Couldn't restore",
            _ => "That didn't work",
        }
    }
}

/// Top bar menus.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Shop,
    Sort,
    /// Right-click on a row's shop badge: show only that shop.
    Pill(i64),
}

pub struct App {
    paths: crate::paths::Paths,
    db: Sender<Cmd>,
    rx: Receiver<Msg>,
    tx: Sender<Msg>,
    updater: Arc<crate::updater::Updater>,
    settings: Settings,
    window: Option<WindowState>,
    hwnd: Option<isize>,

    ready: bool,
    shown: bool,
    /// When to set the title bar theme again after the window first shows.
    title_theme_at: Option<f64>,
    started: f64,
    model: Arc<Model>,
    info: Option<DbInfo>,
    just_updated: Option<String>,

    // View
    shop_filter: Option<i64>,
    sort: Sort,
    view: Vec<Arc<Row>>,
    pos: HashMap<i64, usize>,
    highlighted: Option<i64>,
    checked: HashSet<i64>,
    scroll_to_highlight: bool,
    known: Option<HashSet<i64>>,
    fresh: HashMap<i64, f64>,
    /// A chip click that may turn into a double-click (open that update in edit mode).
    chip_click: Option<(i64, usize, f64)>,

    // Layers
    menu: Option<(Menu, f64)>,
    menu_anchor: egui::Rect,
    menu_list: shoplist::ShopList,
    dialog: Option<(DialogKind, Life)>,
    confirm: Option<Confirm>,
    batch_life: Option<Life>,
    batch_count: usize,
    toasts: Toasts,
    fab: fab::Fab,
    /// Screenshot runs: scroll the Price list to this offset once.
    shot_scroll: Option<f32>,
    tips: overlay::TipHost,
    backdrop: paint::Backdrop,

    // Requests in flight
    next_tag: u64,
    pending: HashMap<u64, Then>,

    // Dialog state
    new_entry: dialogs::NewEntry,
    entry: dialogs::EntryUi,
    shops_ui: dialogs::ShopsUi,
    history: dialogs::HistoryUi,
    data: data::DataUi,
    upd: updates::UpdatesUi,
    startup_check_at: Option<f64>,
    quit_after_update: bool,

    // Pages and the portal
    page: Page,
    page_since: f64,
    portal: crate::portal::Handle,
    pm: Arc<crate::portal::PortalModel>,
    p_pending: HashMap<u64, portal_ui::PThen>,
    sale: sales::SaleUi,
    wl: warranty::WarrantyUi,
    pl: prices::PricesUi,
    settings_ui: settings_dlg::SettingsUi,
    conflict: Option<portal_ui::ConflictUi>,
    same_day: Option<portal_ui::SameDayUi>,
    was_focused: bool,
    /// Where the top bar's filter buttons were last drawn (menus anchor there).
    shop_btn_rect: egui::Rect,
    sort_btn_rect: egui::Rect,
    shots: Option<shots::Runner>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, boot: Boot) -> App {
        let Boot { paths, db, just_updated, settings, window, frozen, tx, rx } = boot;
        let db = worker::spawn(db, frozen, tx.clone());
        let now = cc.egui_ctx.input(|i| i.time);
        let portal = crate::portal::spawn(paths.data_dir.clone(), tx.clone());
        portal.send(crate::portal::PCmd::Configure(settings.portal.clone()));
        let just_updated = just_updated.and_then(|v| v.get("to").and_then(|t| t.as_str()).filter(|s| !s.is_empty()).map(str::to_owned));
        // The window starts hidden; show it with data, or after 3 s whatever happens.
        cc.egui_ctx.request_repaint_after(Duration::from_secs(3));
        App {
            paths,
            db,
            rx,
            tx,
            updater: Arc::new(crate::updater::Updater::default()),
            settings,
            window,
            hwnd: None,
            ready: false,
            shown: false,
            title_theme_at: None,
            started: now,
            model: Arc::new(Model::default()),
            info: None,
            just_updated,
            shop_filter: None,
            sort: Sort::Newest,
            view: Vec::new(),
            pos: HashMap::new(),
            highlighted: None,
            checked: HashSet::new(),
            scroll_to_highlight: false,
            known: None,
            fresh: HashMap::new(),
            chip_click: None,
            menu: None,
            menu_anchor: egui::Rect::NOTHING,
            menu_list: Default::default(),
            dialog: None,
            confirm: None,
            batch_life: None,
            batch_count: 0,
            toasts: Toasts::default(),
            fab: fab::Fab::default(),
            shot_scroll: None,
            tips: Default::default(),
            backdrop: Default::default(),
            next_tag: 1,
            pending: HashMap::new(),
            new_entry: Default::default(),
            entry: Default::default(),
            shops_ui: Default::default(),
            history: Default::default(),
            data: Default::default(),
            upd: Default::default(),
            startup_check_at: None,
            quit_after_update: false,
            page: Page::Events,
            page_since: now,
            portal,
            pm: Default::default(),
            p_pending: HashMap::new(),
            sale: Default::default(),
            wl: Default::default(),
            pl: Default::default(),
            settings_ui: Default::default(),
            conflict: None,
            same_day: None,
            was_focused: true,
            shop_btn_rect: egui::Rect::NOTHING,
            sort_btn_rect: egui::Rect::NOTHING,
            shots: shots::Runner::from_env(),
        }
    }

    fn now(ctx: &Context) -> f64 {
        ctx.input(|i| i.time)
    }

    // ── Requests ───────────────────────────────────────────────────────────

    fn run(&mut self, op: Op, then: Then) {
        let tag = self.next_tag;
        self.next_tag += 1;
        self.pending.insert(tag, then);
        let _ = self.db.send(Cmd::Run { tag, op });
    }

    fn toast(&mut self, ctx: &Context, title: impl Into<String>, o: ToastOpts) {
        let now = Self::now(ctx);
        self.toasts.push(now, title, o);
        ctx.request_repaint();
    }

    fn success(&mut self, ctx: &Context, title: impl Into<String>) {
        self.toast(ctx, title, ToastOpts { kind: ToastKind::Success, ..Default::default() });
    }

    fn error(&mut self, ctx: &Context, title: &str, msg: &str) {
        let body = msg.trim();
        self.toast(ctx, title, ToastOpts { kind: ToastKind::Error, body: (!body.is_empty()).then(|| body.to_owned()), ..Default::default() });
    }

    /// "#n" for a row in the current view, else "Entry".
    fn label(&self, id: i64) -> String {
        self.pos.get(&id).map(|n| format!("#{}", n + 1)).unwrap_or_else(|| "Entry".into())
    }

    // ── Model ──────────────────────────────────────────────────────────────

    fn set_model(&mut self, ctx: &Context, m: Arc<Model>) {
        let now = Self::now(ctx);
        match &mut self.known {
            None => self.known = Some(m.rows.iter().map(|r| r.ev.id).collect()),
            Some(k) => {
                for r in &m.rows {
                    if k.insert(r.ev.id) {
                        self.fresh.insert(r.ev.id, now);
                    }
                }
            }
        }
        if let Some(h) = self.highlighted {
            if !m.by_id.contains_key(&h) {
                self.highlighted = None;
            }
        }
        self.checked.retain(|id| m.by_id.contains_key(id));
        if let Some(f) = self.shop_filter {
            if !m.shops.iter().any(|s| s.id == f && s.total_events > 0) {
                self.shop_filter = None;
            }
        }
        self.model = m;
        self.rebuild_view();
        if self.dialog.is_some_and(|(d, l)| d == DialogKind::Entry && !l.closing) && self.model.row(self.entry.id).is_none() {
            self.close_dialog(ctx);
        }
    }

    fn rebuild_view(&mut self) {
        let mut v: Vec<Arc<Row>> = match self.shop_filter {
            None => self.model.rows.clone(),
            Some(f) => self.model.rows.iter().filter(|r| r.ev.shop_id == f).cloned().collect(),
        };
        match self.sort {
            Sort::Newest => v.sort_by(|a, b| b.ev.datetime.cmp(&a.ev.datetime)),
            Sort::Oldest => v.sort_by(|a, b| a.ev.datetime.cmp(&b.ev.datetime)),
            Sort::Shop => v.sort_by_cached_key(|r| (r.ev.shop_name.to_lowercase(), std::cmp::Reverse(r.ev.datetime.clone()))),
        }
        self.pos = v.iter().enumerate().map(|(i, r)| (r.ev.id, i)).collect();
        self.view = v;
    }

    fn set_filter(&mut self, f: Option<i64>, s: Sort) {
        if f != self.shop_filter || s != self.sort {
            self.shop_filter = f;
            self.sort = s;
            self.rebuild_view();
        }
    }

    fn highlight(&mut self, id: Option<i64>) {
        if self.highlighted != id {
            self.highlighted = id;
            self.scroll_to_highlight = id.is_some();
        }
    }

    /// Shops by how often they're used, then most recent, then name.
    fn ranked_shops(shops: &[Shop]) -> Vec<&Shop> {
        let mut v: Vec<&Shop> = shops.iter().collect();
        v.sort_by(|a, b| {
            b.total_events
                .cmp(&a.total_events)
                .then_with(|| b.last_event_at.as_deref().unwrap_or("").cmp(a.last_event_at.as_deref().unwrap_or("")))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        v
    }

    // ── Pump ───────────────────────────────────────────────────────────────

    fn pump(&mut self, ctx: &Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Db(worker::Msg::Ready(m, info)) => {
                    self.set_model(ctx, m);
                    self.info = Some(info);
                    self.ready = true;
                    if let Some(v) = self.just_updated.take() {
                        self.success(ctx, format!("Updated to version {v}"));
                    }
                    if self.settings.check_at_startup {
                        self.startup_check_at = Some(Self::now(ctx) + 1.5);
                    }
                }
                Msg::Db(worker::Msg::Reply(r)) => self.on_reply(ctx, r),
                Msg::Update(u) => self.on_update(ctx, u),
                Msg::Picked(what, path) => self.on_picked(what, path),
                Msg::Color(shop, hex) => self.on_color(shop, hex),
                Msg::Portal(m) => self.on_portal(ctx, m),
                Msg::Activate => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
        }
    }

    fn on_reply(&mut self, ctx: &Context, r: Reply) {
        let Reply { tag, result, model } = r;
        if tag == 0 {
            if let Err(e) = result {
                self.toast(ctx, "Couldn't open the data", ToastOpts { kind: ToastKind::Error, body: Some(e), ms: Some(60_000), ..Default::default() });
            }
            return;
        }
        let Some(then) = self.pending.remove(&tag) else { return };
        if let Some(m) = model {
            self.set_model(ctx, m);
        }
        let out = match result {
            Ok(o) => o,
            Err(e) => {
                match then {
                    Then::AddShop => self.shops_ui.error = Some(e),
                    Then::AddEvent => {
                        self.new_entry.saving = false;
                        self.error(ctx, "Couldn't save", &e);
                    }
                    Then::History => {
                        self.history.records = Some(Vec::new());
                        self.error(ctx, "Couldn't load History", &e);
                    }
                    Then::Export | Then::Import | Then::Restore => {
                        self.data.busy = None;
                        self.error(ctx, then.fail_title(), &e);
                    }
                    t => self.error(ctx, t.fail_title(), &e),
                }
                return;
            }
        };
        match then {
            Then::Resolve { id, label } => {
                let history_id = match out {
                    Out::HistoryIds(v) => v.first().copied(),
                    _ => None,
                };
                self.toast(
                    ctx,
                    format!("{label} resolved"),
                    ToastOpts { kind: ToastKind::Success, action: Some(("Undo".into(), ToastAction::Undo { id, history_id })), ..Default::default() },
                );
            }
            Then::Reopen { label } => self.toast(ctx, format!("{label} reopened"), ToastOpts::default()),
            Then::ResolveMany { n } => {
                self.checked.clear();
                self.success(ctx, format!("{n} resolved"));
            }
            Then::Delete { n } => {
                self.checked.clear();
                let title = if n == 1 { "Deleted".to_string() } else { format!("{n} deleted") };
                self.toast(ctx, title, ToastOpts { kind: ToastKind::Delete, body: Some("Kept in History for 60 days".into()), ..Default::default() });
            }
            Then::AddEvent => {
                self.new_entry.saving = false;
                if let Out::Id(id) = out {
                    self.highlight(Some(id));
                }
                self.success(ctx, "Saved");
                if self.dialog.is_some_and(|(d, l)| d == DialogKind::New && !l.closing) {
                    self.close_dialog(ctx);
                }
            }
            Then::AddEntry => {
                self.entry.add.clear();
                self.entry.scroll_end = true;
            }
            Then::EditEntry => {
                self.entry.editing = None;
                self.entry.focus_add = true;
            }
            Then::DeleteEntry { index } => self.toast(ctx, format!("Update {} deleted", index + 1), ToastOpts { kind: ToastKind::Delete, ..Default::default() }),
            Then::ChangeShop | Then::Undo => {}
            Then::AddShop => {
                self.shops_ui.name.clear();
                self.shops_ui.error = None;
            }
            Then::UpdateShop { rename } => {
                if rename {
                    self.shops_ui.renaming = None;
                }
            }
            Then::DeleteShop { name, had } => {
                let body = (had > 0).then(|| "Its entries are kept in History for 60 days".to_string());
                self.toast(ctx, format!("{name} deleted"), ToastOpts { kind: ToastKind::Delete, body, ..Default::default() });
            }
            Then::History => {
                if let Out::History(v) = out {
                    self.history.records = Some(v);
                }
            }
            Then::Export => {
                self.data.busy = None;
                if let Out::Path(p) = out {
                    self.toast(ctx, "Saved", ToastOpts { kind: ToastKind::Success, body: Some(p.display().to_string()), ..Default::default() });
                }
            }
            Then::Import => {
                self.data.busy = None;
                if let Out::Added(n) = out {
                    if n > 0 {
                        self.success(ctx, format!("Imported {}", crate::format::plural(n, "entry", "entries")));
                    } else {
                        self.toast(ctx, "Nothing new to import", ToastOpts::default());
                    }
                }
            }
            Then::Restore => {
                self.data.busy = None;
                if let Out::Path(p) = out {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.toast(ctx, "Restored", ToastOpts { kind: ToastKind::Success, body: Some(format!("Previous data saved as {name}")), ..Default::default() });
                }
            }
        }
    }

    // ── Actions (actions.ts) ───────────────────────────────────────────────

    fn resolve(&mut self, id: i64) {
        let label = self.label(id);
        self.run(Op::SetStatus { ids: vec![id], status: "resolved" }, Then::Resolve { id, label });
    }

    fn reopen(&mut self, id: i64) {
        let label = self.label(id);
        self.run(Op::SetStatus { ids: vec![id], status: "pending" }, Then::Reopen { label });
    }

    fn resolve_many(&mut self, ids: Vec<i64>) {
        let n = ids.len();
        self.run(Op::SetStatus { ids, status: "resolved" }, Then::ResolveMany { n });
    }

    fn ask(&mut self, ctx: &Context, title: String, label: &'static str, danger: bool, run: ConfirmRun) {
        self.confirm = Some(Confirm { title, label, danger, run: Some(run), life: Life::open(Self::now(ctx)) });
    }

    fn ask_delete(&mut self, ctx: &Context, ids: Vec<i64>) {
        if ids.is_empty() {
            return;
        }
        let title = if ids.len() == 1 { format!("Delete {}?", self.label(ids[0])) } else { format!("Delete {} entries?", ids.len()) };
        self.ask(ctx, title, "Delete", true, ConfirmRun::DeleteEvents(ids));
    }

    fn run_confirm(&mut self, run: ConfirmRun) {
        match run {
            ConfirmRun::DeleteEvents(ids) => {
                let n = ids.len();
                self.run(Op::DeleteEvents { ids }, Then::Delete { n });
            }
            ConfirmRun::DeleteShop { id, name, had } => self.run(Op::DeleteShop { id }, Then::DeleteShop { name, had }),
            ConfirmRun::Move { id, shop } => self.run(Op::ChangeShop { id, shop }, Then::ChangeShop),
            ConfirmRun::DeleteProduct { id, label } => self.wl_delete(id, label),
            ConfirmRun::SwitchStatus { id, status, prev, label } => self.wl_set_status(id, status, prev, label),
            ConfirmRun::DeletePrice { id, label } => self.pl_delete(id, label),
            ConfirmRun::RemoveCatalog { types, name } => self.pl_catalog_remove(types, name),
        }
    }

    fn close_confirm(&mut self, ctx: &Context) {
        if let Some(c) = &mut self.confirm {
            if !c.life.closing {
                c.life = c.life.close(Self::now(ctx));
            }
        }
    }

    fn sorted_checked(&self) -> Vec<i64> {
        // Selection order doesn't matter to the DB; keep the view order for stable toasts.
        let mut v: Vec<i64> = self.checked.iter().copied().collect();
        v.sort_by_key(|id| self.pos.get(id).copied().unwrap_or(usize::MAX));
        v
    }

    // ── Dialogs ────────────────────────────────────────────────────────────

    fn open(&mut self, ctx: &Context, d: DialogKind) {
        let now = Self::now(ctx);
        self.menu = None;
        match d {
            DialogKind::New => self.new_entry = dialogs::NewEntry { focus_list: true, ..Default::default() },
            DialogKind::Shops => self.shops_ui = dialogs::ShopsUi { focus_name: true, ..Default::default() },
            DialogKind::History => {
                self.history = dialogs::HistoryUi { focus_search: true, ..Default::default() };
                self.run(Op::History, Then::History);
            }
            DialogKind::Data => self.data.busy = None,
            DialogKind::Updates => {
                if self.upd.progress.is_none() {
                    self.check_updates(false);
                }
            }
            DialogKind::Settings => self.settings_ui = settings_dlg::SettingsUi::open(&self.settings),
            DialogKind::Entry | DialogKind::Product | DialogKind::Price | DialogKind::Catalog | DialogKind::SameDay | DialogKind::Conflict => {}
        }
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        self.dialog = Some((d, Life::open(now)));
    }

    fn open_entry(&mut self, ctx: &Context, id: i64, edit: Option<usize>, add: bool) {
        let entries = self.model.row(id).map(|r| r.entries.clone()).unwrap_or_default();
        self.entry = dialogs::EntryUi { id, ..Default::default() };
        if let Some(i) = edit.filter(|&i| i < entries.len()) {
            self.entry.editing = Some(i);
            self.entry.draft = entries[i].text.clone();
            self.entry.focus_edit = true;
        } else {
            self.entry.focus_add = true;
        }
        let _ = add;
        self.open(ctx, DialogKind::Entry);
    }

    fn close_dialog(&mut self, ctx: &Context) {
        if let Some((_, life)) = &mut self.dialog {
            if !life.closing {
                *life = life.close(Self::now(ctx));
                ctx.memory_mut(|m| {
                    if let Some(f) = m.focused() {
                        m.surrender_focus(f);
                    }
                });
            }
        }
    }

    fn dialog_open(&self, d: DialogKind) -> bool {
        self.dialog.is_some_and(|(k, l)| k == d && !l.closing)
    }

    fn any_dialog(&self) -> bool {
        self.dialog.is_some_and(|(_, l)| !l.closing)
    }

    fn any_confirm(&self) -> bool {
        self.confirm.as_ref().is_some_and(|c| !c.life.closing)
    }

    fn portal_on(&self) -> bool {
        crate::portal::demo::on() || self.settings.portal.configured()
    }

    /// The pages with a tab, in tab order: Events alone without the portal, otherwise every
    /// page not hidden in Settings (never none).
    fn pages(&self) -> Vec<Page> {
        if !self.portal_on() {
            return vec![Page::Events];
        }
        let v: Vec<Page> = Page::ALL.into_iter().filter(|p| !self.settings.page_hidden(p.key())).collect();
        if v.is_empty() {
            vec![Page::Events]
        } else {
            v
        }
    }

    /// The tab row shows (more than one page to switch between).
    fn tabs_on(&self) -> bool {
        self.pages().len() > 1
    }

    fn set_page(&mut self, ctx: &Context, p: Page) {
        if p == self.page {
            return;
        }
        self.page = p;
        self.page_since = Self::now(ctx);
        self.menu = None;
        self.pl.close_menu();
        self.wl.close_menu();
        if p == Page::Prices {
            self.pl.focus_search = true;
        }
        if p != Page::Events && self.pm.account.is_some() {
            self.portal.send(crate::portal::PCmd::Sync { full: false });
        }
    }

    fn set_theme(&mut self, ctx: &Context, theme: Theme) {
        self.settings.theme = theme;
        theme::set_theme(ctx, theme);
        self.save_settings();
    }

    fn save_settings(&self) {
        let s = self.settings.clone();
        std::thread::spawn(move || s.save());
    }

    // ── Keyboard (useShortcuts + modal/popover/confirm keys) ───────────────

    fn keys(&mut self, ctx: &Context) {
        let ctrl_n = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N));
        if ctrl_n && !self.any_dialog() && !self.any_confirm() {
            match self.page {
                Page::Events => self.open(ctx, DialogKind::New),
                Page::Warranty => self.open_product(ctx, None),
                Page::Sales => self.sale.focus = Some(sales::Field::Sale),
                Page::Prices => self.open_price(ctx, None),
            }
            return;
        }
        // Presses only, no auto-repeat, for Enter/Delete in the confirm dialog.
        let fresh = |k: Key| {
            ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. } if *key == k)))
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if self.close_popover() {
                return;
            }
            if self.any_confirm() {
                self.close_confirm(ctx);
            } else if let Some((d, l)) = self.dialog {
                if l.closing {
                    return;
                }
                match d {
                    DialogKind::Entry if self.entry.editing.is_some() => {
                        self.entry.editing = None;
                    }
                    DialogKind::Shops if self.shops_ui.renaming.is_some() => {
                        self.shops_ui.renaming = None;
                    }
                    DialogKind::Updates if self.upd.progress.is_some() => {}
                    _ => self.close_dialog(ctx),
                }
            } else if !self.checked.is_empty() {
                self.checked.clear();
            } else if self.highlighted.is_some() {
                self.highlighted = None;
            }
            return;
        }
        if self.any_confirm() {
            let danger = self.confirm.as_ref().is_some_and(|c| c.danger);
            if fresh(Key::Enter) || (danger && fresh(Key::Delete)) {
                ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Enter);
                    i.consume_key(Modifiers::NONE, Key::Delete);
                });
                if let Some(run) = self.confirm.as_mut().and_then(|c| c.run.take()) {
                    self.close_confirm(ctx);
                    self.run_confirm(run);
                }
            }
            return;
        }
        if self.any_dialog() || self.dialog.is_some() {
            return;
        }
        // Page switching between the shown tabs: Ctrl E / S / W / P, Ctrl + the tab's place
        // (1, 2, 3…), or Ctrl Tab / Ctrl Shift Tab to step through.
        if self.portal_on() {
            let pages = self.pages();
            let mut go = None;
            for (i, p) in pages.iter().enumerate() {
                let digit = [Key::Num1, Key::Num2, Key::Num3, Key::Num4][i];
                if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND, digit) | inp.consume_key(Modifiers::COMMAND, p.letter())) {
                    go = Some(*p);
                }
            }
            let at = pages.iter().position(|p| *p == self.page).unwrap_or(0);
            let n = pages.len();
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab)) {
                go = Some(pages[(at + n - 1) % n]);
            } else if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND, Key::Tab)) {
                go = Some(pages[(at + 1) % n]);
            }
            if let Some(p) = go {
                ctx.memory_mut(|m| {
                    if let Some(f) = m.focused() {
                        m.surrender_focus(f);
                    }
                });
                self.set_page(ctx, p);
                return;
            }
            // Ctrl F on the Price list: the floating search button's glide into the box.
            if self.page == Page::Prices && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                self.search_glide(ctx);
                return;
            }
        }
        if self.menu.is_some() {
            return;
        }
        let text_focus = ctx.egui_wants_keyboard_input();
        let any_focus = ctx.memory(|m| m.focused().is_some());
        if text_focus {
            return;
        }
        if self.page != Page::Events {
            if self.page == Page::Warranty && ctx.input(|i| i.key_pressed(Key::Slash)) {
                self.wl.focus_search = true;
            }
            return;
        }
        let n = self.view.len();
        let at = self.highlighted.and_then(|h| self.pos.get(&h).copied());
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && !i.modifiers.ctrl && !i.modifiers.alt);
        let move_to = |app: &mut App, i: isize| {
            if n == 0 {
                return;
            }
            let i = i.clamp(0, n as isize - 1) as usize;
            let id = app.view[i].ev.id;
            app.highlight(Some(id));
        };
        if pressed(Key::ArrowDown) {
            move_to(self, at.map_or(0, |a| a as isize + 1));
        } else if pressed(Key::ArrowUp) {
            move_to(self, at.map_or(0, |a| a as isize - 1));
        } else if pressed(Key::Home) {
            move_to(self, 0);
        } else if pressed(Key::End) {
            move_to(self, n as isize - 1);
        } else if pressed(Key::Enter) && !any_focus {
            if let Some(a) = at {
                let r = self.view[a].clone();
                if r.done() {
                    self.open_entry(ctx, r.ev.id, None, false);
                } else {
                    self.resolve(r.ev.id);
                }
            }
        } else if pressed(Key::Space) && !any_focus {
            if let Some(a) = at {
                let id = self.view[a].ev.id;
                if !self.checked.remove(&id) {
                    self.checked.insert(id);
                }
            }
        } else if pressed(Key::Delete) {
            let ids = if !self.checked.is_empty() { self.sorted_checked() } else { self.highlighted.into_iter().collect() };
            self.ask_delete(ctx, ids);
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.checked = self.view.iter().map(|r| r.ev.id).collect();
        }
    }

    /// Closes whichever popover is open. Returns whether one was.
    fn close_popover(&mut self) -> bool {
        if self.menu.take().is_some() {
            return true;
        }
        if self.entry.shop_open.take().is_some() {
            return true;
        }
        if self.shops_ui.colors.take().is_some() {
            return true;
        }
        self.wl.close_menu() || self.pl.close_menu()
    }

    // ── Window state ───────────────────────────────────────────────────────

    fn track_window(&mut self, ctx: &Context) {
        let (inner, outer, maximized, minimized, ppp) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false), v.native_pixels_per_point.unwrap_or(1.0))
        });
        let mut w = self.window.unwrap_or_default();
        w.maximized = maximized;
        w.visible = true;
        w.decorated = true;
        if !maximized && !minimized {
            if let (Some(inner), Some(outer)) = (inner, outer) {
                w.width = (inner.width() * ppp).round() as u32;
                w.height = (inner.height() * ppp).round() as u32;
                w.x = (outer.min.x * ppp).round() as i32;
                w.y = (outer.min.y * ppp).round() as i32;
                w.prev_x = w.x;
                w.prev_y = w.y;
            }
        }
        if w.width > 0 {
            self.window = Some(w);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if self.hwnd.is_none() {
            self.hwnd = data::hwnd_of(frame);
        }
        self.pump(ctx);
        let now = Self::now(ctx);
        if !self.shown && (self.ready || now - self.started > 3.0) {
            self.shown = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            // A title bar theme set while the window is hidden doesn't stick (Windows
            // repaints the frame with the system theme when it first shows); set it again.
            self.title_theme_at = Some(now + 0.15);
            ctx.request_repaint_after(Duration::from_millis(160));
        }
        if self.title_theme_at.is_some_and(|at| now >= at) {
            self.title_theme_at = None;
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(if theme::dark() { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
        }
        if let Some(at) = self.startup_check_at {
            if now >= at {
                self.startup_check_at = None;
                self.check_updates(true);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(at - now));
            }
        }
        if self.quit_after_update {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        // Back in the window after a while: catch up with the web.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused && self.portal_on() && self.pm.account.is_some() {
            let stale = self.pm.synced_at.is_none_or(|t| crate::portal::now_millis() - t > 5 * 60 * 1000);
            if stale && !self.pm.syncing {
                self.portal.send(crate::portal::PCmd::Sync { full: false });
            }
        }
        self.was_focused = focused;
        if let Some(mut r) = self.shots.take() {
            r.tick(self, ctx);
            self.shots = Some(r);
        }
        self.track_window(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.keys(&ctx);
        let screen = ctx.content_rect();
        // A hidden page (or a portal page with the portal gone) hands over to the first shown tab.
        let pages = self.pages();
        if !pages.contains(&self.page) {
            self.set_page(&ctx, pages[0]);
        }
        let top_h = topbar::height(screen.width(), self.tabs_on(), self.page == Page::Events);
        let panel = egui::Rect::from_min_max(egui::pos2(screen.left() + 8.0, screen.top() + top_h), egui::pos2(screen.right() - 8.0, screen.bottom() - 8.0));
        self.backdrop.paint(ui.painter(), screen, panel);
        self.topbar(ui, screen, top_h);
        match self.page {
            Page::Events if self.ready => {
                if self.model.rows.is_empty() {
                    self.empty(ui, panel);
                } else {
                    self.table(ui, panel);
                }
            }
            Page::Events => {}
            Page::Sales => self.sales_page(ui, panel),
            Page::Warranty => self.warranty_page(ui, panel),
            Page::Prices => self.prices_page(ui, panel),
        }
        self.toasts.inset = self.fab(&ctx, panel);
        self.batch_bar(&ctx);
        self.dialogs(&ctx);
        self.confirm_layer(&ctx);
        self.menus(&ctx);
        if let Some(a) = self.toasts.show(&ctx) {
            match a {
                ToastAction::Undo { id, history_id } => self.run(Op::UndoStatus { id, status: "pending", history_id }, Then::Undo),
                ToastAction::ViewUpdates => self.open(&ctx, DialogKind::Updates),
                ToastAction::Portal(w) => self.portal_undo(w),
            }
        }
        self.tips.show(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(w) = self.window {
            w.save();
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        if self.db.send(Cmd::Checkpoint { reply: tx }).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::t().bg_canvas.to_normalized_gamma_f32()
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

impl App {
    /// No entries: just the line; the floating + adds one.
    fn empty(&mut self, ui: &mut egui::Ui, panel: egui::Rect) {
        let k = theme::t();
        let title = widgets::text(ui, "No entries yet", theme::font(theme::size::MD, 600), k.text_primary);
        widgets::put_center(ui.painter(), &title, panel.center(), k.text_primary);
    }

    fn confirm_layer(&mut self, ctx: &Context) {
        let now = Self::now(ctx);
        let Some(c) = &self.confirm else { return };
        if c.life.done(now, 0.22) {
            self.confirm = None;
            return;
        }
        let phase = c.life.phase(now, 0.22);
        if phase.t < 1.0 || phase.closing {
            ctx.request_repaint();
        }
        let (title, label, danger) = (c.title.clone(), c.label, c.danger);
        match overlay::confirm(ctx, &title, label, danger, phase) {
            overlay::ConfirmOut::Confirm => {
                if let Some(run) = self.confirm.as_mut().and_then(|c| c.run.take()) {
                    self.close_confirm(ctx);
                    self.run_confirm(run);
                }
            }
            overlay::ConfirmOut::Cancel => self.close_confirm(ctx),
            overlay::ConfirmOut::None => {}
        }
    }

    fn batch_bar(&mut self, ctx: &Context) {
        let now = Self::now(ctx);
        let n = self.checked.len();
        match (&mut self.batch_life, n > 0) {
            (None, true) => self.batch_life = Some(Life::open(now)),
            (Some(l), false) if !l.closing => self.batch_life = None,
            (Some(l), true) if l.closing => *l = Life::open(now),
            _ => {}
        }
        let Some(life) = self.batch_life else { return };
        if n > 0 {
            self.batch_count = n;
        }
        let p = life.phase(now, widgets::T_BASE as f64);
        if p.t < 1.0 {
            ctx.request_repaint();
        }
        let e = widgets::ease_out(p.t);
        let ids = self.sorted_checked();
        let pending: Vec<i64> = ids.iter().copied().filter(|id| self.model.row(*id).is_some_and(|r| !r.done())).collect();
        let mut act = None;
        topbar::batch(ctx, self.batch_count, !pending.is_empty(), e, &mut act);
        match act {
            Some(topbar::BatchAct::Done) => self.resolve_many(pending),
            Some(topbar::BatchAct::Delete) => self.ask_delete(ctx, ids),
            Some(topbar::BatchAct::Clear) => self.checked.clear(),
            None => {}
        }
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.paths.data_dir.clone()
    }
}
