//! The portal thread. It owns the Firestore client, the sign-in and the cache; the UI sends
//! `PCmd`s and gets a fresh `PortalModel` back after every change.
//!
//! Sync (no polling; the UI asks on start, on opening a page, before saves and on focus):
//! - First time, after Shift+click, or weekly: a full read of `sales`, `product_tracker` and
//!   `shops`, anchored at the newest `audit_log` row's server timestamp.
//! - Otherwise: `audit_log where timestamp > anchor − 10 min`, de-duplicated by audit id.
//!   Per document, a final delete drops it from the cache (no read); anything else re-fetches
//!   just that document. Rows this app wrote itself are skipped.
//!
//! Every write is one atomic commit: the document plus the `audit_log` row the web portal
//! writes for the same action. Edits carry Firestore's `updateTime` precondition. With no
//! connection a write is applied to the cache, queued, and sent on the next sync.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use chrono::NaiveDateTime;
use crossbeam_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::auth::{self, Session};
use super::cache::Cache;
use super::fs::{self, Doc, Fs, FsError, Pre, Write};
use super::model::{self, PortalModel, PriceItem, Product, Sale};
use super::{now_millis, AUDIT, PRICES, PRODUCTS, SALES, SHOPS};
use crate::settings::PortalSettings;

pub enum PCmd {
    Configure(PortalSettings),
    SignIn,
    SignedIn(Result<Session, String>),
    SignOut,
    Sync { full: bool },
    /// Sync, then report the sales already saved for `date`.
    CheckDay { tag: u64, date: String },
    Write { tag: u64, w: PWrite },
}

/// A change. Ids are made by the caller, so an undo can name the document at once.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PWrite {
    CreateSale { id: String, date: String, sale: f64, cost: f64, profit: f64 },
    /// `base`: the `updateTime` the edit started from ("" = no precondition).
    UpdateSale { id: String, base: String, date: String, sale: f64, cost: f64, profit: f64 },
    DeleteSale { id: String },
    /// `when`: "%Y-%m-%dT%H:%M" shop time.
    CreateProduct { id: String, track_num: Option<i64>, shop: String, desc: String, sn: String, note: String, when: String },
    UpdateProduct { id: String, base: String, shop: String, desc: String, sn: String, note: String, when: String },
    SetStatus { id: String, status: String },
    DeleteProduct { id: String },
    /// Put a deleted document back exactly as it was (undo).
    Restore { coll: String, id: String, fields: Map<String, Value> },
    /// Price list. `price`: whole Tk.
    CreatePrice { id: String, brand: String, typ: String, model: String, price: i64, notes: String },
    UpdatePrice { id: String, base: String, brand: String, typ: String, model: String, price: i64, notes: String },
    /// Only the price (the quick edit).
    SetPrice { id: String, price: i64 },
    DeletePrice { id: String },
    /// The brand or type list (`kind`: "brands" | "types") after adding, renaming or removing
    /// one. `action`: create | update | delete; a rename (`from` → `to`) also rewrites that
    /// field on every price that used the old name, as the web portal does.
    Catalog { kind: String, list: Vec<String>, action: String, from: String, to: String },
}

#[derive(Debug)]
pub struct WriteOk {
    pub id: String,
    /// Saved locally, not sent yet.
    pub queued: bool,
    pub track_num: Option<i64>,
    /// The document as it was before the write (for undo).
    pub before: Option<Map<String, Value>>,
}

#[derive(Debug)]
pub enum WriteErr {
    /// Someone changed it on the web first: their version.
    Conflict(Doc),
    Deleted,
    Failed(String),
}

pub enum PMsg {
    Model(Arc<PortalModel>),
    Done { tag: u64, result: Result<WriteOk, WriteErr> },
    Day { tag: u64, date: String, existing: Vec<Sale> },
    Notice(String),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<PCmd>,
    cancel: Arc<AtomicBool>,
}

impl Handle {
    pub fn send(&self, c: PCmd) {
        if matches!(c, PCmd::SignIn) {
            self.cancel.store(false, Ordering::Relaxed);
        }
        let _ = self.tx.send(c);
    }
    pub fn cancel_sign_in(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn spawn(data_dir: PathBuf, out: Sender<crate::Msg>) -> Handle {
    let (tx, rx) = crossbeam_channel::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let h = Handle { tx: tx.clone(), cancel: cancel.clone() };
    std::thread::Builder::new()
        .name("portal".into())
        .spawn(move || {
            let mut w = W { cfg: PortalSettings::default(), fs: None, cache: None, session: None, data_dir, out, me: tx, cancel, st: Status::default() };
            w.run(rx);
        })
        .ok();
    h
}

#[derive(Default)]
struct Status {
    syncing: bool,
    error: Option<String>,
    synced_at: Option<i64>,
    signing_in: bool,
    /// When a sync last found no connection (cleared by the next good one).
    offline_at: Option<i64>,
}

struct W {
    cfg: PortalSettings,
    fs: Option<Fs>,
    cache: Option<Cache>,
    session: Option<Session>,
    data_dir: PathBuf,
    out: Sender<crate::Msg>,
    me: Sender<PCmd>,
    cancel: Arc<AtomicBool>,
    st: Status,
}

/// A document's fields as plain JSON.
type Fields = Map<String, Value>;

const OVERLAP_MS: i64 = 10 * 60 * 1000;
/// A same-day check answers from the cache when the last sync is younger than this.
const DAY_FRESH_MS: i64 = 2 * 60 * 1000;
/// After a failed sync, writes skip the network (straight to the queue) for this long.
const OFFLINE_HOLD_MS: i64 = 60 * 1000;
const WEEK_MS: i64 = 7 * 24 * 3600 * 1000;
const SETTINGS: &str = "settings";
/// Writes per commit (Firestore allows 500).
const COMMIT_MAX: usize = 450;

/// (settings document, list field, per-price field) for a catalog kind.
fn cat_doc(kind: &str) -> (&'static str, &'static str, &'static str) {
    if kind == "types" {
        ("price_list_types", "types", "type")
    } else {
        ("price_list_brands", "brands", "brand")
    }
}

/// `new Date().toISOString()`.
fn iso_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn one(k: &str, v: Value) -> Value {
    let mut m = Map::new();
    m.insert(k.to_string(), v);
    Value::Object(m)
}

fn ts_millis(rfc: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(rfc).ok().map(|d| d.timestamp_millis())
}

fn rfc(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn pick(m: &Map<String, Value>, keys: &[&str]) -> Map<String, Value> {
    keys.iter().map(|k| (k.to_string(), m.get(*k).cloned().unwrap_or(Value::Null))).collect()
}

fn pct(sale: f64, profit: f64) -> f64 {
    if sale > 0.0 {
        profit / sale
    } else {
        0.0
    }
}

impl W {
    fn run(&mut self, rx: Receiver<PCmd>) {
        while let Ok(c) = rx.recv() {
            match c {
                PCmd::Configure(cfg) => self.configure(cfg),
                PCmd::SignIn => self.sign_in(),
                PCmd::SignedIn(r) => {
                    self.st.signing_in = false;
                    match r {
                        Ok(s) => {
                            self.session = Some(s);
                            self.st.error = None;
                            self.sync(false);
                        }
                        Err(e) => {
                            self.st.error = Some(e);
                            self.publish();
                        }
                    }
                }
                PCmd::SignOut => {
                    Session::forget(&self.cfg);
                    self.session = None;
                    if let Some(c) = &self.cache {
                        c.wipe();
                    }
                    self.st = Status::default();
                    self.publish();
                }
                PCmd::Sync { full } => self.sync(full),
                PCmd::CheckDay { tag, date } => {
                    // Answer from the cache when it's fresh, or when we're offline anyway:
                    // a sync here is what made saving take seconds.
                    let fresh = self.st.synced_at.is_some_and(|t| now_millis() - t < DAY_FRESH_MS);
                    if !fresh && !self.offline_recently() {
                        self.sync(false);
                    }
                    let existing = self.cache.as_ref().map(|c| c.all(SALES).iter().map(|(d, p)| Sale::from_doc(d, *p)).filter(|s| s.date == date).collect()).unwrap_or_default();
                    self.send(PMsg::Day { tag, date, existing });
                }
                PCmd::Write { tag, w } => {
                    let result = self.write(w);
                    self.publish();
                    self.send(PMsg::Done { tag, result });
                }
            }
        }
    }

    fn send(&self, m: PMsg) {
        let _ = self.out.send(crate::Msg::Portal(m));
        crate::wake();
    }

    fn configure(&mut self, cfg: PortalSettings) {
        if super::demo::on() {
            self.cfg = cfg;
            if self.cache.is_none() {
                match Cache::open(&self.data_dir.join("portal_demo.db")) {
                    Ok(mut c) => {
                        super::demo::seed(&mut c, super::shop_now());
                        self.cache = Some(c);
                    }
                    Err(e) => self.st.error = Some(format!("Couldn't open portal_demo.db: {e}")),
                }
            }
            self.fs = None;
            self.session = Some(Session::demo());
            self.st.synced_at = Some(now_millis());
            self.publish();
            return;
        }
        let same_project = cfg.project_id.trim() == self.cfg.project_id.trim();
        let same_auth = same_project && cfg.api_key.trim() == self.cfg.api_key.trim();
        self.cfg = cfg;
        if !self.cfg.configured() {
            self.fs = None;
            self.session = None;
            self.publish();
            return;
        }
        if !self.connect(!same_project, !same_auth) {
            self.publish();
            return;
        }
        self.publish();
        if self.session.is_some() {
            self.sync(false);
        }
    }

    /// Opens the cache, the Firestore client and the saved sign-in, whichever isn't open yet.
    /// Called again before each sync, so a cache that was briefly locked (the previous copy
    /// still closing after an update) or a sign-in saved meanwhile is picked up without a
    /// restart. Returns false when the cache can't be opened.
    fn connect(&mut self, fresh_fs: bool, fresh_session: bool) -> bool {
        if self.cache.is_none() {
            // A few tries: right after an update the previous copy may still hold the file.
            let path = self.data_dir.join("portal_cache.db");
            let mut last = String::new();
            for attempt in 0..5 {
                match Cache::open(&path) {
                    Ok(c) => {
                        self.cache = Some(c);
                        break;
                    }
                    Err(e) => {
                        last = e.to_string();
                        if attempt < 4 {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                        }
                    }
                }
            }
            if self.cache.is_none() {
                self.st.error = Some(format!("Couldn't open portal_cache.db: {last}"));
                return false;
            }
        }
        let project = self.cfg.project_id.trim().to_string();
        if let Some(c) = &self.cache {
            if c.meta("project").as_deref() != Some(project.as_str()) {
                c.wipe();
                c.set_meta("project", &project);
            }
        }
        if self.fs.is_none() || fresh_fs {
            self.fs = Some(Fs::new(&project));
        }
        if self.session.is_none() || fresh_session {
            self.session = Session::load(&self.cfg);
        }
        true
    }

    fn sign_in(&mut self) {
        if self.st.signing_in {
            return;
        }
        self.st.signing_in = true;
        self.st.error = None;
        self.publish();
        let (cfg, me, cancel) = (self.cfg.clone(), self.me.clone(), self.cancel.clone());
        std::thread::Builder::new()
            .name("portal-sign-in".into())
            .spawn(move || {
                let r = auth::sign_in(&cfg, cancel);
                let _ = me.send(PCmd::SignedIn(r));
            })
            .ok();
    }

    fn token(&mut self) -> Result<String, FsError> {
        let s = self.session.as_mut().ok_or_else(|| FsError::Auth("not signed in".into()))?;
        s.id_token(&self.cfg).map_err(|e| if auth::is_offline(&e) { FsError::Offline(e) } else { FsError::Auth(e) })
    }

    fn publish(&self) {
        let mut m = PortalModel {
            account: self.session.as_ref().map(|s| s.account.clone()),
            syncing: self.st.syncing,
            synced_at: self.st.synced_at,
            error: self.st.error.clone(),
            signing_in: self.st.signing_in,
            ..Default::default()
        };
        if let (Some(c), true) = (&self.cache, self.session.is_some()) {
            m.loaded = c.meta("anchor").is_some();
            m.synced_at = m.synced_at.or(c.meta_i64("synced_at"));
            m.sales = c.all(SALES).iter().map(|(d, p)| Sale::from_doc(d, *p)).collect();
            m.sales.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
            m.products = c.all(PRODUCTS).iter().map(|(d, p)| Product::from_doc(d, *p)).collect();
            model::sort_products(&mut m.products);
            let mut names: Vec<String> = c.all(SHOPS).iter().filter_map(|(d, _)| d.fields.get("name").and_then(Value::as_str).map(str::to_owned)).collect();
            names.sort_by_key(|n| n.to_lowercase());
            m.shops = model::unified_shops(names.into_iter());
            m.off_days = c.meta("off_days").and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok()).unwrap_or_default().into_iter().collect();
            m.queued = c.queued();
            m.prices = c.all(PRICES).iter().map(|(d, p)| PriceItem::from_doc(d, *p)).collect();
            m.prices.sort_by_cached_key(|p| (p.brand.to_lowercase(), p.model.to_lowercase()));
            let list = |key: &str, dflt: &[&str]| -> Vec<String> {
                c.meta(key).and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok()).filter(|v| !v.is_empty()).unwrap_or_else(|| dflt.iter().map(|s| s.to_string()).collect())
            };
            m.price_brands = list("price_brands", &model::DEFAULT_BRANDS);
            m.price_types = list("price_types", &model::DEFAULT_TYPES);
        }
        self.send(PMsg::Model(Arc::new(m)));
    }

    // ── Sync ──

    fn sync(&mut self, full: bool) {
        if super::demo::on() {
            self.st.synced_at = Some(now_millis());
            self.publish();
            return;
        }
        if self.session.is_none() || self.fs.is_none() || self.cache.is_none() {
            if !self.cfg.configured() || !self.connect(false, false) || self.session.is_none() {
                self.publish();
                return;
            }
            if self.st.error.as_deref().is_some_and(|e| e.starts_with("Couldn't open portal_cache.db")) {
                self.st.error = None;
            }
        }
        self.st.syncing = true;
        self.publish();
        let r = self.sync_inner(full);
        self.st.syncing = false;
        match r {
            Ok(()) => {
                self.st.error = None;
                self.st.offline_at = None;
                let now = now_millis();
                self.st.synced_at = Some(now);
                if let Some(c) = &self.cache {
                    c.set_meta("synced_at", &now.to_string());
                }
            }
            Err(e) => {
                if let FsError::Offline(_) = e {
                    self.st.offline_at = Some(now_millis());
                }
                if let FsError::Auth(_) = e {
                    if let Some(s) = &mut self.session {
                        s.invalidate();
                    }
                }
                self.st.error = Some(match e {
                    FsError::Offline(_) => "No connection".to_string(),
                    FsError::Auth(m) => format!("Sign in again ({m})"),
                    other => other.to_string(),
                });
            }
        }
        self.publish();
    }

    fn sync_inner(&mut self, full: bool) -> Result<(), FsError> {
        let token = self.token()?;
        self.flush(&token)?;
        let (fs, cache) = (self.fs.as_ref().unwrap(), self.cache.as_mut().unwrap());
        let now = now_millis();
        let anchor = cache.meta("anchor");
        let stale = cache.meta_i64("last_full").is_none_or(|t| now - t > WEEK_MS);
        if full || anchor.is_none() || stale {
            // Anchor first, so changes made during the read are picked up by the next delta.
            let latest = fs.run_query(&token, fs::audit_latest())?;
            let anchor = latest.first().and_then(|d| d.fields.get("timestamp")).and_then(|t| t.get("$ts")).and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| rfc(now));
            let sales = fs.list_all(&token, SALES)?;
            let products = fs.list_all(&token, PRODUCTS)?;
            let shops = fs.list_all(&token, SHOPS)?;
            let prices = fs.list_all(&token, PRICES)?;
            cache.replace_all(SALES, &sales);
            cache.replace_all(PRODUCTS, &products);
            cache.replace_all(SHOPS, &shops);
            cache.replace_all(PRICES, &prices);
            cache.set_meta("prices_full", "1");
            cache.set_meta("anchor", &anchor);
            cache.set_meta("last_full", &now.to_string());
            cache.set_meta("off_days_at", "0");
        } else if let Some(anchor) = anchor {
            let mut since = ts_millis(&anchor).unwrap_or(now) - OVERLAP_MS;
            let mut newest = ts_millis(&anchor).unwrap_or(0);
            // doc → last action, in timestamp order.
            let mut last: HashMap<(&'static str, String), String> = HashMap::new();
            loop {
                let rows = fs.run_query(&token, fs::audit_since(&rfc(since), 300))?;
                let n = rows.len();
                for r in &rows {
                    let ts = r.fields.get("timestamp").and_then(|t| t.get("$ts")).and_then(Value::as_str).and_then(ts_millis).unwrap_or(since);
                    newest = newest.max(ts);
                    since = since.max(ts);
                    if cache.seen(&r.id) {
                        continue;
                    }
                    cache.mark_seen(&r.id, ts);
                    let coll = match r.fields.get("entityType").and_then(Value::as_str) {
                        Some("sale") => SALES,
                        Some("product") => PRODUCTS,
                        Some("price_list") => PRICES,
                        _ => continue,
                    };
                    // Brand / type list rows: the lists are read below on every sync.
                    let Some(id) = r.fields.get("entityId").and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "settings" && *s != "sys") else { continue };
                    let action = r.fields.get("action").and_then(Value::as_str).unwrap_or("update").to_string();
                    last.insert((coll, id.to_string()), action);
                }
                if n < 300 {
                    break;
                }
            }
            for coll in [SALES, PRODUCTS, PRICES] {
                let mut fetch = Vec::new();
                for ((c, id), action) in &last {
                    if *c != coll || cache.get(coll, id).is_some_and(|(_, pending)| pending) {
                        continue;
                    }
                    if action == "delete" {
                        cache.remove(coll, id);
                    } else {
                        fetch.push(id.clone());
                    }
                }
                if !fetch.is_empty() {
                    let (found, missing) = fs.batch_get(&token, coll, &fetch)?;
                    for d in &found {
                        cache.put(coll, d, false);
                    }
                    for id in &missing {
                        cache.remove(coll, id);
                    }
                }
            }
            cache.set_meta("anchor", &rfc(newest));
            cache.prune_seen(newest - 2 * OVERLAP_MS);
        }
        // Price list: a cache from before the page existed has no copy yet.
        let mut reread = cache.meta("prices_full").is_none();
        // The brand and type lists (two small reads). The web portal renames a brand by
        // rewriting the prices without audit rows, so a list changed elsewhere means
        // reading the price list again.
        let (found, _) = fs.batch_get(&token, SETTINGS, &["price_list_brands".to_string(), "price_list_types".to_string()])?;
        for d in &found {
            let list_key = if d.id == "price_list_types" { "types" } else { "brands" };
            let at = d.fields.get("updatedAt").and_then(Value::as_str).unwrap_or("").to_string();
            let at_key = format!("price_{list_key}_at");
            let was = cache.meta(&at_key);
            if was.as_deref() != Some(at.as_str()) {
                reread |= was.is_some();
                let list: Vec<String> = d.fields.get(list_key).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
                cache.set_meta(&format!("price_{list_key}"), &serde_json::to_string(&list).unwrap_or_default());
                cache.set_meta(&at_key, &at);
            }
        }
        if reread {
            let prices = fs.list_all(&token, PRICES)?;
            cache.replace_all(PRICES, &prices);
            cache.set_meta("prices_full", "1");
        }
        // Store off days (for the missing-days warning): at most every 6 hours.
        if cache.meta_i64("off_days_at").is_none_or(|t| now - t > 6 * 3600 * 1000) {
            if let Ok(doc) = fs.get(&token, "settings", "store_off_days") {
                let days: Vec<String> = doc
                    .and_then(|d| d.fields.get("offDays").and_then(Value::as_array).cloned())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|o| o.as_str().map(str::to_owned).or_else(|| o.get("date").and_then(Value::as_str).map(str::to_owned)))
                    .collect();
                cache.set_meta("off_days", &serde_json::to_string(&days).unwrap_or_default());
                cache.set_meta("off_days_at", &now.to_string());
            }
        }
        Ok(())
    }

    /// Send queued offline writes, oldest first. Stops (Err) while still offline.
    fn flush(&mut self, token: &str) -> Result<(), FsError> {
        let queue = self.cache.as_ref().map(|c| c.queue()).unwrap_or_default();
        for (seq, op) in queue {
            let Ok(w) = serde_json::from_value::<PWrite>(op) else {
                self.cache.as_ref().unwrap().dequeue(seq);
                continue;
            };
            let label = describe(&w);
            match self.exec(token, w.clone()) {
                Ok(ok) => {
                    self.cache.as_ref().unwrap().dequeue(seq);
                    if let (PWrite::CreateProduct { track_num: Some(asked), .. }, Some(got)) = (&w, ok.track_num) {
                        if *asked != got {
                            self.send(PMsg::Notice(format!("#{asked} was taken on the web, saved as #{got}")));
                        }
                    }
                }
                Err(FsError::Offline(m)) => return Err(FsError::Offline(m)),
                Err(e) => {
                    self.cache.as_ref().unwrap().dequeue(seq);
                    self.refetch(token, &w);
                    let why = match e {
                        FsError::Conflict => "it changed on the web".to_string(),
                        FsError::NotFound => "it was deleted on the web".to_string(),
                        other => other.to_string(),
                    };
                    self.send(PMsg::Notice(format!("An offline change to {label} wasn't sent: {why}")));
                }
            }
        }
        Ok(())
    }

    fn refetch(&self, token: &str, w: &PWrite) {
        let (coll, id) = target(w);
        let (Some(fs), Some(c)) = (&self.fs, &self.cache) else { return };
        match fs.get(token, coll, &id) {
            Ok(Some(d)) => c.put(coll, &d, false),
            Ok(None) => c.remove(coll, &id),
            Err(_) => {}
        }
    }

    // ── Writes ──

    fn write(&mut self, w: PWrite) -> Result<WriteOk, WriteErr> {
        if self.session.is_none() || self.cache.is_none() {
            return Err(WriteErr::Failed("Not signed in to the portal.".into()));
        }
        if super::demo::on() {
            let (coll, id) = target(&w);
            let before = self.cache.as_ref().unwrap().get(coll, &id).map(|(d, _)| d.fields);
            let mut ok = self.apply_locally(w, false);
            ok.before = before;
            return Ok(ok);
        }
        // No sync first: edits carry the `updateTime` precondition, so the server refuses a
        // stale one and the conflict path below fetches the newer copy.
        // An edit that started from an older version than the cache now holds.
        if let PWrite::UpdateSale { id, base, .. } | PWrite::UpdateProduct { id, base, .. } | PWrite::UpdatePrice { id, base, .. } = &w {
            let coll = target(&w).0;
            match self.cache.as_ref().unwrap().get(coll, id) {
                None => return Err(WriteErr::Deleted),
                Some((d, _)) if !base.is_empty() && !d.update_time.is_empty() && d.update_time != *base => return Err(WriteErr::Conflict(d)),
                _ => {}
            }
        }
        if self.offline_recently() {
            return Ok(self.queue_locally(w));
        }
        let token = match self.token() {
            Ok(t) => t,
            Err(FsError::Offline(_)) => {
                self.st.offline_at = Some(now_millis());
                return Ok(self.queue_locally(w));
            }
            Err(e) => return Err(WriteErr::Failed(e.to_string())),
        };
        // Older offline changes go first, so a change to the same document lands in order.
        if self.cache.as_ref().is_some_and(|c| c.queued() > 0) {
            if let Err(FsError::Offline(_)) = self.flush(&token) {
                self.st.offline_at = Some(now_millis());
                return Ok(self.queue_locally(w));
            }
        }
        let before = {
            let (coll, id) = target(&w);
            self.cache.as_ref().unwrap().get(coll, &id).map(|(d, _)| d.fields)
        };
        match self.exec(&token, w.clone()) {
            Ok(mut ok) => {
                ok.before = before;
                Ok(ok)
            }
            Err(FsError::Offline(_)) => {
                self.st.offline_at = Some(now_millis());
                Ok(self.queue_locally(w))
            }
            Err(FsError::Conflict) | Err(FsError::NotFound) => {
                let (coll, id) = target(&w);
                match self.fs.as_ref().unwrap().get(&token, coll, &id) {
                    Ok(Some(d)) => {
                        self.cache.as_ref().unwrap().put(coll, &d, false);
                        Err(WriteErr::Conflict(d))
                    }
                    Ok(None) => {
                        self.cache.as_ref().unwrap().remove(coll, &id);
                        Err(WriteErr::Deleted)
                    }
                    Err(e) => Err(WriteErr::Failed(e.to_string())),
                }
            }
            Err(e) => Err(WriteErr::Failed(e.to_string())),
        }
    }

    fn offline_recently(&self) -> bool {
        self.st.offline_at.is_some_and(|t| now_millis() - t < OFFLINE_HOLD_MS)
    }

    fn author(&self) -> String {
        self.session.as_ref().map(|s| s.account.author()).unwrap_or_else(|| "Authorized User".into())
    }

    /// The document fields a write produces, from the cache's current copy.
    fn fields_for(&self, w: &PWrite) -> (Option<Fields>, Option<Fields>) {
        let c = self.cache.as_ref().unwrap();
        let (coll, id) = target(w);
        let cur = c.get(coll, &id).map(|(d, _)| d.fields);
        let author = self.author();
        let after = match w {
            PWrite::CreateSale { date, sale, cost, profit, .. } => Some(obj(json!({
                "date": date, "sale": sale, "profit": profit, "cost": cost, "profitPct": pct(*sale, *profit), "enteredBy": author
            }))),
            PWrite::UpdateSale { date, sale, cost, profit, .. } => {
                Some(obj(json!({ "date": date, "sale": sale, "profit": profit, "cost": cost, "profitPct": pct(*sale, *profit) })))
            }
            PWrite::CreateProduct { shop, desc, sn, note, when, .. } | PWrite::UpdateProduct { shop, desc, sn, note, when, .. } => {
                let dt = NaiveDateTime::parse_from_str(when, "%Y-%m-%dT%H:%M").unwrap_or_else(|_| super::shop_now());
                let (date_label, time_label) = model::date_time_labels(dt);
                Some(obj(json!({
                    "shop": shop.trim(), "desc": desc.trim(), "sn": sn.trim(), "note": note.trim(),
                    "dateLabel": date_label, "timeLabel": time_label, "dateISO": dt.format("%Y-%m-%d").to_string(), "enteredBy": author
                })))
            }
            PWrite::SetStatus { status, .. } => {
                Some(obj(json!({ "status": status, "soldAtMillis": if status == "sold" { json!(now_millis()) } else { Value::Null } })))
            }
            PWrite::Restore { fields, .. } => Some(fields.clone()),
            PWrite::CreatePrice { brand, typ, model, price, notes, .. } => {
                let at = iso_now();
                Some(obj(json!({ "brand": model::stored_brand(brand), "type": typ.trim(), "model": model.trim(), "price": price, "notes": notes.trim(), "createdAt": at, "updatedAt": at })))
            }
            PWrite::UpdatePrice { brand, typ, model, price, notes, .. } => {
                let at = iso_now();
                let created = cur.as_ref().and_then(|c| c.get("createdAt")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| at.clone());
                Some(obj(json!({ "brand": model::stored_brand(brand), "type": typ.trim(), "model": model.trim(), "price": price, "notes": notes.trim(), "updatedAt": at, "createdAt": created })))
            }
            PWrite::SetPrice { price, .. } => Some(obj(json!({ "price": price, "updatedAt": iso_now() }))),
            PWrite::DeleteSale { .. } | PWrite::DeleteProduct { .. } | PWrite::DeletePrice { .. } | PWrite::Catalog { .. } => None,
        };
        (cur, after)
    }

    fn queue_locally(&mut self, w: PWrite) -> WriteOk {
        self.apply_locally(w, true)
    }

    /// Applies a write to the cache; `queue`: also keep it to send later (shown as pending).
    fn apply_locally(&mut self, w: PWrite, queue: bool) -> WriteOk {
        if let PWrite::Catalog { kind, list, action, from, to } = &w {
            let (doc, list_key, field) = cat_doc(kind);
            let c = self.cache.as_ref().unwrap();
            c.set_meta(&format!("price_{list_key}"), &serde_json::to_string(list).unwrap_or_default());
            if action == "update" && !from.trim().is_empty() {
                for (mut d, pending) in c.all(PRICES) {
                    if d.fields.get(field).and_then(Value::as_str).is_some_and(|v| v.trim().eq_ignore_ascii_case(from.trim())) {
                        d.fields.insert(field.into(), json!(to.trim()));
                        c.put(PRICES, &d, pending || queue);
                    }
                }
            }
            if queue {
                c.enqueue(&serde_json::to_value(&w).unwrap_or_default());
            }
            return WriteOk { id: doc.into(), queued: queue, track_num: None, before: None };
        }
        let (coll, id) = target(&w);
        let (cur, after) = self.fields_for(&w);
        let mut w = w;
        let mut track = None;
        let c = self.cache.as_ref().unwrap();
        match (&mut w, after) {
            (PWrite::DeleteSale { .. } | PWrite::DeleteProduct { .. } | PWrite::DeletePrice { .. }, _) => c.remove(coll, &id),
            (PWrite::CreateProduct { track_num, .. }, Some(mut f)) => {
                let n = track_num.unwrap_or_else(|| model::next_track_num(c.all(PRODUCTS).iter().map(|(d, _)| Product::from_doc(d, false).track_num)));
                *track_num = Some(n);
                track = Some(n);
                f.insert("trackNum".into(), json!(n));
                f.insert("status".into(), json!("unmarked"));
                f.insert("soldAtMillis".into(), Value::Null);
                f.insert("createdAtMillis".into(), json!(now_millis()));
                c.put(coll, &Doc { id: id.clone(), fields: f, update_time: String::new() }, queue);
            }
            (_, Some(f)) => {
                let mut merged = cur.clone().unwrap_or_default();
                merged.extend(f);
                let ut = c.get(coll, &id).map(|(d, _)| d.update_time).unwrap_or_default();
                c.put(coll, &Doc { id: id.clone(), fields: merged, update_time: ut }, queue);
            }
            _ => {}
        }
        if queue {
            c.enqueue(&serde_json::to_value(&w).unwrap_or_default());
        }
        WriteOk { id, queued: queue, track_num: track, before: cur }
    }

    /// Sends one write (and its audit row) as a single commit, then updates the cache.
    fn exec(&self, token: &str, w: PWrite) -> Result<WriteOk, FsError> {
        if let PWrite::Catalog { kind, list, action, from, to } = &w {
            return self.exec_catalog(token, kind, list, action, from, to);
        }
        let (coll, id) = target(&w);
        let (cur, after) = self.fields_for(&w);
        let author = self.author();
        let audit_id = super::auto_id();
        let fs = self.fs.as_ref().unwrap();
        let audit = |entity: &str, action: &str, before: Value, after: Value| Write::Set {
            coll: AUDIT,
            id: audit_id.clone(),
            fields: obj(json!({
                "entityType": entity, "entityId": id, "action": action, "before": before, "after": after,
                "author": author, "timestampMillis": now_millis()
            })),
            mask: None,
            server_time: vec!["timestamp"],
            pre: Pre::None,
        };
        let entity = match coll {
            SALES => "sale",
            PRODUCTS => "product",
            _ => "price_list",
        };
        let opt = |m: &Option<Map<String, Value>>| m.clone().map(Value::Object).unwrap_or(Value::Null);
        let mut track = None;
        let (writes, new_fields): (Vec<Write>, Option<Map<String, Value>>) = match &w {
            PWrite::CreateSale { .. } => {
                let f = after.clone().unwrap_or_default();
                (
                    vec![
                        Write::Set { coll, id: id.clone(), fields: f.clone(), mask: None, server_time: vec!["createdAt"], pre: Pre::Missing },
                        audit(entity, "create", Value::Null, Value::Object(f.clone())),
                    ],
                    Some(f),
                )
            }
            PWrite::UpdateSale { base, .. } | PWrite::UpdateProduct { base, .. } => {
                let f = after.clone().unwrap_or_default();
                let mask: Vec<String> = f.keys().cloned().collect();
                let before = cur.as_ref().map(|c| {
                    if coll == SALES {
                        pick(c, &["date", "sale", "profit", "cost", "profitPct", "enteredBy"])
                    } else {
                        pick(c, &["shop", "desc", "sn", "note", "status", "trackNum", "dateLabel", "timeLabel"])
                    }
                });
                let mut audit_after = f.clone();
                if coll == SALES {
                    // Like the web portal: the audit keeps who entered it.
                    let by = cur.as_ref().and_then(|c| c.get("enteredBy")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| author.clone());
                    audit_after.insert("enteredBy".into(), json!(by));
                }
                let pre = if base.is_empty() { Pre::Exists } else { Pre::UpdateTime(base.clone()) };
                let mut merged = cur.clone().unwrap_or_default();
                merged.extend(f.clone());
                (vec![Write::Set { coll, id: id.clone(), fields: f, mask: Some(mask), server_time: vec![], pre }, audit(entity, "update", opt(&before), Value::Object(audit_after))], Some(merged))
            }
            PWrite::CreateProduct { track_num, .. } => {
                let products = self.cache.as_ref().unwrap().all(PRODUCTS);
                let mut used: Vec<i64> = products.iter().filter(|(d, _)| d.id != id).map(|(d, _)| Product::from_doc(d, false).track_num).collect();
                let mut n = track_num.unwrap_or_else(|| model::next_track_num(used.iter().copied()));
                // Confirm on the server, so two devices never take the same number.
                while !fs.run_query(token, fs::track_num_taken(n))?.is_empty() {
                    used.push(n);
                    n = model::next_track_num(used.iter().copied());
                }
                track = Some(n);
                let mut f = after.clone().unwrap_or_default();
                f.insert("status".into(), json!("unmarked"));
                f.insert("soldAtMillis".into(), Value::Null);
                f.insert("trackNum".into(), json!(n));
                f.insert("createdAtMillis".into(), json!(now_millis()));
                (
                    vec![
                        Write::Set { coll, id: id.clone(), fields: f.clone(), mask: None, server_time: vec!["createdAt"], pre: Pre::Missing },
                        audit(entity, "create", Value::Null, Value::Object(f.clone())),
                    ],
                    Some(f),
                )
            }
            PWrite::SetStatus { status, .. } => {
                let f = after.clone().unwrap_or_default();
                let c = cur.clone().unwrap_or_default();
                let ctx = |st: Value| {
                    let mut m = pick(&c, &["desc", "sn", "shop", "trackNum"]);
                    m.insert("status".into(), st);
                    Value::Object(m)
                };
                let prev = c.get("status").cloned().filter(|v| v.is_string()).unwrap_or(json!("unmarked"));
                let mut merged = c.clone();
                merged.extend(f.clone());
                (
                    vec![
                        Write::Set { coll, id: id.clone(), fields: f.clone(), mask: Some(vec!["status".into(), "soldAtMillis".into()]), server_time: vec![], pre: Pre::Exists },
                        audit(entity, "status_change", ctx(prev), ctx(json!(status))),
                    ],
                    Some(merged),
                )
            }
            PWrite::CreatePrice { .. } => {
                let f = after.clone().unwrap_or_default();
                (vec![Write::Set { coll, id: id.clone(), fields: f.clone(), mask: None, server_time: vec![], pre: Pre::Missing }, audit(entity, "create", Value::Null, Value::Object(f.clone()))], Some(f))
            }
            PWrite::UpdatePrice { base, .. } => {
                let f = after.clone().unwrap_or_default();
                let mask: Vec<String> = f.keys().cloned().collect();
                let mut payload = f.clone();
                payload.remove("createdAt");
                let pre = if base.is_empty() { Pre::Exists } else { Pre::UpdateTime(base.clone()) };
                let mut merged = cur.clone().unwrap_or_default();
                merged.extend(f.clone());
                (vec![Write::Set { coll, id: id.clone(), fields: f, mask: Some(mask), server_time: vec![], pre }, audit(entity, "update", opt(&cur), Value::Object(payload))], Some(merged))
            }
            PWrite::SetPrice { price, .. } => {
                let f = after.clone().unwrap_or_default();
                let old = cur.as_ref().and_then(|c| c.get("price")).cloned().unwrap_or(Value::Null);
                let mut merged = cur.clone().unwrap_or_default();
                merged.extend(f.clone());
                (
                    vec![
                        Write::Set { coll, id: id.clone(), fields: f, mask: Some(vec!["price".into(), "updatedAt".into()]), server_time: vec![], pre: Pre::Exists },
                        audit(entity, "update", one("price", old), one("price", json!(price))),
                    ],
                    Some(merged),
                )
            }
            PWrite::Catalog { .. } => unreachable!("sent by exec_catalog"),
            PWrite::DeleteSale { .. } | PWrite::DeleteProduct { .. } | PWrite::DeletePrice { .. } => {
                if cur.is_none() {
                    return Ok(WriteOk { id, queued: false, track_num: None, before: None });
                }
                (vec![Write::Delete { coll, id: id.clone(), pre: Pre::Exists }, audit(entity, "delete", opt(&cur), Value::Null)], None)
            }
            PWrite::Restore { fields, .. } => (
                vec![
                    Write::Set { coll, id: id.clone(), fields: fields.clone(), mask: None, server_time: vec![], pre: Pre::Missing },
                    audit(entity, "create", Value::Null, Value::Object(fields.clone())),
                ],
                Some(fields.clone()),
            ),
        };
        let res = match fs.commit(token, writes) {
            Ok(r) => r,
            // A queued create that already went through before the connection dropped.
            Err(FsError::Conflict) if matches!(w, PWrite::CreateSale { .. } | PWrite::CreateProduct { .. } | PWrite::CreatePrice { .. } | PWrite::Restore { .. }) => {
                if let Ok(Some(d)) = fs.get(token, coll, &id) {
                    let n = Product::from_doc(&d, false).track_num;
                    self.cache.as_ref().unwrap().put(coll, &d, false);
                    return Ok(WriteOk { id, queued: false, track_num: (coll == PRODUCTS).then_some(n), before: None });
                }
                return Err(FsError::Conflict);
            }
            Err(e) => return Err(e),
        };
        let c = self.cache.as_ref().unwrap();
        c.mark_seen(&audit_id, now_millis());
        match new_fields {
            Some(mut f) => {
                if matches!(w, PWrite::CreateSale { .. } | PWrite::CreateProduct { .. }) {
                    f.insert("createdAt".into(), json!({ "$ts": res.commit_time }));
                }
                c.put(coll, &Doc { id: id.clone(), fields: f, update_time: res.update_times.first().cloned().unwrap_or_default() }, false);
            }
            None => c.remove(coll, &id),
        }
        Ok(WriteOk { id, queued: false, track_num: track, before: None })
    }

    /// Saves a brand or type list (and, for a rename, the prices that used the old name).
    fn exec_catalog(&self, token: &str, kind: &str, list: &[String], action: &str, from: &str, to: &str) -> Result<WriteOk, FsError> {
        let (doc, list_key, field) = cat_doc(kind);
        let fs = self.fs.as_ref().unwrap();
        let c = self.cache.as_ref().unwrap();
        let at = iso_now();
        let mut fields = Map::new();
        fields.insert(list_key.into(), json!(list));
        fields.insert("updatedAt".into(), json!(at));
        let (before, after) = match action {
            "create" => (Value::Null, one(field, json!(to))),
            "delete" => (one(field, json!(from)), Value::Null),
            _ => (one(field, json!(from)), one(field, json!(to))),
        };
        let audit_id = super::auto_id();
        let mut writes = vec![
            Write::Set { coll: SETTINGS, id: doc.into(), fields, mask: Some(vec![list_key.into(), "updatedAt".into()]), server_time: vec![], pre: Pre::None },
            Write::Set {
                coll: AUDIT,
                id: audit_id.clone(),
                fields: obj(json!({
                    "entityType": "price_list", "entityId": "settings", "action": action, "before": before, "after": after,
                    "author": self.author(), "timestampMillis": now_millis()
                })),
                mask: None,
                server_time: vec!["timestamp"],
                pre: Pre::None,
            },
        ];
        // A rename rewrites the field on every price that used the old name.
        let mut renamed: Vec<Doc> = Vec::new();
        if action == "update" && !from.trim().is_empty() {
            for (mut d, _) in c.all(PRICES) {
                if d.fields.get(field).and_then(Value::as_str).is_some_and(|v| v.trim().eq_ignore_ascii_case(from.trim())) {
                    writes.push(Write::Set { coll: PRICES, id: d.id.clone(), fields: obj(one(field, json!(to.trim()))), mask: Some(vec![field.into()]), server_time: vec![], pre: Pre::Exists });
                    d.fields.insert(field.into(), json!(to.trim()));
                    renamed.push(d);
                }
            }
        }
        let mut times: Vec<String> = Vec::new();
        let mut rest = writes;
        while !rest.is_empty() {
            let tail = rest.split_off(rest.len().min(COMMIT_MAX));
            let res = fs.commit(token, rest)?;
            times.extend(res.update_times);
            rest = tail;
        }
        c.mark_seen(&audit_id, now_millis());
        c.set_meta(&format!("price_{list_key}"), &serde_json::to_string(list).unwrap_or_default());
        c.set_meta(&format!("price_{list_key}_at"), &at);
        // update_times: settings, audit, then one per renamed price.
        for (i, mut d) in renamed.into_iter().enumerate() {
            d.update_time = times.get(i + 2).cloned().unwrap_or_default();
            c.put(PRICES, &d, false);
        }
        Ok(WriteOk { id: doc.into(), queued: false, track_num: None, before: None })
    }
}

fn target(w: &PWrite) -> (&'static str, String) {
    match w {
        PWrite::CreateSale { id, .. } | PWrite::UpdateSale { id, .. } | PWrite::DeleteSale { id } => (SALES, id.clone()),
        PWrite::CreateProduct { id, .. } | PWrite::UpdateProduct { id, .. } | PWrite::SetStatus { id, .. } | PWrite::DeleteProduct { id } => (PRODUCTS, id.clone()),
        PWrite::Restore { coll, id, .. } => (
            match coll.as_str() {
                SALES => SALES,
                PRICES => PRICES,
                _ => PRODUCTS,
            },
            id.clone(),
        ),
        PWrite::CreatePrice { id, .. } | PWrite::UpdatePrice { id, .. } | PWrite::SetPrice { id, .. } | PWrite::DeletePrice { id } => (PRICES, id.clone()),
        PWrite::Catalog { kind, .. } => (SETTINGS, cat_doc(kind).0.to_string()),
    }
}

fn describe(w: &PWrite) -> String {
    match w {
        PWrite::CreateSale { date, .. } | PWrite::UpdateSale { date, .. } => format!("the {date} sale"),
        PWrite::CreateProduct { desc, .. } | PWrite::UpdateProduct { desc, .. } => format!("“{}”", desc.trim()),
        PWrite::CreatePrice { model, .. } | PWrite::UpdatePrice { model, .. } => format!("“{}”", model.trim()),
        PWrite::Catalog { kind, .. } => format!("the {} list", if kind == "types" { "type" } else { "brand" }),
        _ => "an entry".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker() -> W {
        let (out, _) = crossbeam_channel::unbounded();
        let (me, _) = crossbeam_channel::unbounded();
        W { cfg: PortalSettings::default(), fs: None, cache: Some(Cache::in_memory()), session: None, data_dir: PathBuf::new(), out, me, cancel: Default::default(), st: Status::default() }
    }

    fn price(id: &str, brand: &str, model: &str) -> Doc {
        Doc { id: id.into(), fields: obj(json!({ "brand": brand, "type": "Mouse", "model": model, "price": 500, "notes": "", "createdAt": "2026-01-02T03:04:05.000Z", "updatedAt": "2026-01-02T03:04:05.000Z" })), update_time: "t0".into() }
    }

    #[test]
    fn renaming_a_brand_rewrites_its_prices() {
        let mut w = worker();
        let c = w.cache.as_ref().unwrap();
        c.put(PRICES, &price("a", "Asus", "X1"), false);
        c.put(PRICES, &price("b", "asus ", "X2"), false);
        c.put(PRICES, &price("c", "Dell", "D1"), false);
        let list = vec!["ASUS ROG".to_string(), "Dell".to_string()];
        w.apply_locally(PWrite::Catalog { kind: "brands".into(), list: list.clone(), action: "update".into(), from: "Asus".into(), to: "ASUS ROG".into() }, false);
        let c = w.cache.as_ref().unwrap();
        let brand = |id: &str| c.get(PRICES, id).unwrap().0.fields["brand"].as_str().unwrap().to_string();
        assert_eq!(brand("a"), "ASUS ROG");
        assert_eq!(brand("b"), "ASUS ROG");
        assert_eq!(brand("c"), "Dell");
        assert_eq!(c.meta("price_brands").unwrap(), serde_json::to_string(&list).unwrap());
    }

    #[test]
    fn price_edits_keep_created_and_stamp_updated() {
        let w = worker();
        w.cache.as_ref().unwrap().put(PRICES, &price("a", "Asus", "X1"), false);
        let (_, after) = w.fields_for(&PWrite::UpdatePrice { id: "a".into(), base: String::new(), brand: "Asus".into(), typ: "Mouse".into(), model: " X1 Pro ".into(), price: 650, notes: String::new() });
        let f = after.unwrap();
        assert_eq!(f["createdAt"], "2026-01-02T03:04:05.000Z");
        assert_ne!(f["updatedAt"], "2026-01-02T03:04:05.000Z");
        assert_eq!(f["model"], "X1 Pro");
        assert_eq!(f["price"], 650);
        let (_, quick) = w.fields_for(&PWrite::SetPrice { id: "a".into(), price: 700 });
        assert_eq!(quick.unwrap().keys().cloned().collect::<Vec<_>>(), vec!["price".to_string(), "updatedAt".to_string()]);
    }

    #[test]
    fn queued_price_writes_round_trip() {
        let w = PWrite::Catalog { kind: "types".into(), list: vec!["RAM".into()], action: "create".into(), from: String::new(), to: "RAM".into() };
        let back: PWrite = serde_json::from_value(serde_json::to_value(&w).unwrap()).unwrap();
        assert!(matches!(back, PWrite::Catalog { ref kind, .. } if kind == "types"));
        assert_eq!(target(&back), (SETTINGS, "price_list_types".to_string()));
    }
}
