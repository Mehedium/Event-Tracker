//! The database thread. It owns the `Db`; the UI sends it `Op`s and gets `Reply`s back, so no
//! query or file write ever runs on the UI thread.
//!
//! Every change answers with a fresh `Model` (all events + shops), like the Tauri build's
//! snapshot. Rows whose stored values didn't change are reused from the previous model, and
//! everything the table shows (parsed updates, Bangla day, date strings) is computed here once.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use crate::db::{parse_entries, Db, DbInfo, Entry, Event, HistoryRecord, Shop};
use crate::format;

/// One incident, ready to draw.
pub struct Row {
    pub ev: Event,
    pub entries: Vec<Entry>,
    pub day: &'static str,
    pub date: String,
    pub time: String,
    /// "18 Oct 26, 02:23 PM" for each update.
    pub entry_times: Vec<String>,
    /// Each update's text as a chip shows it (one line).
    pub chips: Vec<String>,
    pub resolved_label: Option<String>,
}

impl Row {
    fn build(ev: Event) -> Row {
        let entries = parse_entries(&ev.notes, &ev.datetime);
        let entry_times = entries.iter().map(|e| format::date_time(&e.time)).collect();
        let chips = entries.iter().map(|e| format::one_line(&e.text)).collect();
        let resolved_label = (ev.status == "resolved").then(|| ev.resolved_at.as_deref().map(format::date_time)).flatten();
        Row {
            day: format::bangla_day(&ev.datetime),
            date: format::date_short(&ev.datetime),
            time: format::time12(&ev.datetime),
            entries,
            entry_times,
            chips,
            resolved_label,
            ev,
        }
    }
    pub fn done(&self) -> bool {
        self.ev.status == "resolved"
    }
    fn same_as(&self, e: &Event) -> bool {
        let a = &self.ev;
        a.id == e.id
            && a.datetime == e.datetime
            && a.notes == e.notes
            && a.status == e.status
            && a.resolved_at == e.resolved_at
            && a.shop_id == e.shop_id
            && a.shop_name == e.shop_name
            && a.shop_color == e.shop_color
    }
}

/// Everything the UI shows from the database. Events are newest first.
#[derive(Default)]
pub struct Model {
    pub rows: Vec<Arc<Row>>,
    pub shops: Vec<Shop>,
    pub by_id: HashMap<i64, usize>,
}

impl Model {
    pub fn row(&self, id: i64) -> Option<&Arc<Row>> {
        self.by_id.get(&id).map(|&i| &self.rows[i])
    }
}

pub struct HistoryRow {
    pub rec: HistoryRecord,
    pub when: String,
    pub text: String,
    pub more: usize,
    pub detail: Option<String>,
    /// Lower-cased shop name and notes, for the search box.
    pub haystack: String,
}

fn detail_for(r: &HistoryRecord) -> Option<String> {
    let d = r.details.as_deref()?;
    if r.action_type != "updated" && r.action_type != "deleted" {
        return None;
    }
    if let Some(rest) = d.strip_prefix("Deleted (was ").and_then(|x| x.strip_suffix(')')) {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Some(format!("Was {rest}"));
        }
    }
    if d.starts_with("Shop deleted") {
        return Some("With its shop".into());
    }
    Some(d.to_string())
}

impl HistoryRow {
    fn build(rec: HistoryRecord) -> HistoryRow {
        let entries = parse_entries(&rec.notes, &rec.timestamp);
        let text = entries.first().map(|e| format::one_line(&e.text)).unwrap_or_default();
        HistoryRow {
            when: format::relative_date_time(&rec.timestamp),
            more: entries.len().saturating_sub(1),
            detail: detail_for(&rec),
            haystack: format!("{}\n{}", rec.shop_name.to_lowercase(), rec.notes.to_lowercase()),
            text,
            rec,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Csv,
    Json,
    Db,
}

pub enum Op {
    AddEvent { shop: String, notes: String },
    ChangeShop { id: i64, shop: String },
    SetStatus { ids: Vec<i64>, status: &'static str },
    UndoStatus { id: i64, status: &'static str, history_id: Option<i64> },
    DeleteEvents { ids: Vec<i64> },
    AddEntry { id: i64, text: String },
    EditEntry { id: i64, index: usize, text: String },
    DeleteEntry { id: i64, index: usize },
    AddShop { name: String },
    UpdateShop { id: i64, name: String, color: String },
    DeleteShop { id: i64 },
    History,
    Export { kind: ExportKind, path: PathBuf },
    ImportJson { path: PathBuf },
    Restore { path: PathBuf, backups: PathBuf },
}

pub enum Out {
    None,
    Id(i64),
    HistoryIds(Vec<i64>),
    History(Vec<HistoryRow>),
    Path(PathBuf),
    Added(usize),
}

pub struct Reply {
    pub tag: u64,
    pub result: Result<Out, String>,
    /// A fresh model after a change (None for reads and failures).
    pub model: Option<Arc<Model>>,
}

pub enum Cmd {
    Run { tag: u64, op: Op },
    /// Before an update: flush + back up, then refuse every later write.
    PrepareForUpdate { version: String, backups: PathBuf, reply: Sender<Result<PathBuf, String>> },
    Unfreeze,
    /// On exit: flush the WAL into tracker.db.
    Checkpoint { reply: Sender<()> },
}

pub enum Msg {
    Ready(Arc<Model>, DbInfo),
    Reply(Reply),
}

pub struct Worker {
    db: Db,
    model: Arc<Model>,
    frozen: Arc<AtomicBool>,
    out: Sender<crate::Msg>,
}

pub fn spawn(db: Db, frozen: Arc<AtomicBool>, out: Sender<crate::Msg>) -> Sender<Cmd> {
    let (tx, rx) = crossbeam_channel::unbounded::<Cmd>();
    std::thread::Builder::new()
        .name("db".into())
        .spawn(move || {
            let mut w = Worker { db, model: Arc::new(Model::default()), frozen, out };
            w.run(rx);
        })
        .expect("db thread");
    tx
}

impl Worker {
    fn send(&self, m: Msg) {
        let _ = self.out.send(crate::Msg::Db(m));
        crate::wake();
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        match (self.refresh(), self.db.info()) {
            (Ok(m), Ok(info)) => self.send(Msg::Ready(m, info)),
            (Err(e), _) | (_, Err(e)) => self.send(Msg::Reply(Reply { tag: 0, result: Err(e), model: None })),
        }
        for cmd in rx {
            match cmd {
                Cmd::Run { tag, op } => {
                    let reply = self.op(tag, op);
                    self.send(Msg::Reply(reply));
                }
                Cmd::PrepareForUpdate { version, backups, reply } => {
                    let r = self.db.prepare_for_update(&backups, &version);
                    if r.is_ok() {
                        // Set before this thread can take another command: nothing lands after the backup.
                        self.frozen.store(true, Ordering::SeqCst);
                    }
                    let _ = reply.send(r);
                }
                Cmd::Unfreeze => self.frozen.store(false, Ordering::SeqCst),
                Cmd::Checkpoint { reply } => {
                    self.db.checkpoint();
                    let _ = reply.send(());
                }
            }
        }
    }

    /// Re-reads events and shops, reusing unchanged rows.
    fn refresh(&mut self) -> Result<Arc<Model>, String> {
        let events = self.db.events()?;
        let shops = self.db.shops()?;
        let prev = &self.model;
        let mut rows = Vec::with_capacity(events.len());
        let mut by_id = HashMap::with_capacity(events.len());
        for (i, e) in events.into_iter().enumerate() {
            by_id.insert(e.id, i);
            let row = match prev.row(e.id) {
                Some(r) if r.same_as(&e) => r.clone(),
                _ => Arc::new(Row::build(e)),
            };
            rows.push(row);
        }
        self.model = Arc::new(Model { rows, shops, by_id });
        Ok(self.model.clone())
    }

    fn op(&mut self, tag: u64, op: Op) -> Reply {
        if self.frozen.load(Ordering::SeqCst) {
            return Reply { tag, result: Err("An update is being installed.".into()), model: None };
        }
        let db = &mut self.db;
        let (result, changed) = match op {
            Op::AddEvent { shop, notes } => (db.add_event(&shop, &notes).map(Out::Id), true),
            Op::ChangeShop { id, shop } => (db.change_shop(id, &shop).map(|_| Out::None), true),
            Op::SetStatus { ids, status } => (db.set_status_many(&ids, status).map(Out::HistoryIds), true),
            Op::UndoStatus { id, status, history_id } => (db.undo_status(id, status, history_id).map(|_| Out::None), true),
            Op::DeleteEvents { ids } => (db.delete_events(&ids).map(|_| Out::None), true),
            Op::AddEntry { id, text } => (db.add_entry(id, &text).map(|_| Out::None), true),
            Op::EditEntry { id, index, text } => (db.edit_entry(id, index, &text).map(|_| Out::None), true),
            Op::DeleteEntry { id, index } => (db.delete_entry(id, index).map(|_| Out::None), true),
            Op::AddShop { name } => (db.add_shop(&name, None).map(Out::Id), true),
            Op::UpdateShop { id, name, color } => (db.update_shop(id, &name, &color).map(|_| Out::None), true),
            Op::DeleteShop { id } => (db.delete_shop(id).map(|_| Out::None), true),
            Op::History => (db.history().map(|v| Out::History(v.into_iter().map(HistoryRow::build).collect())), false),
            Op::Export { kind, path } => {
                let r = match kind {
                    ExportKind::Csv => db.export_csv(&path),
                    ExportKind::Json => db.export_json(&path),
                    ExportKind::Db => db.backup_to(&path),
                };
                (r.map(|_| Out::Path(path)), false)
            }
            Op::ImportJson { path } => (db.import_json(&path).map(Out::Added), true),
            Op::Restore { path, backups } => (db.restore_from(&path, &backups).map(Out::Path), true),
        };
        if result.is_err() || !changed {
            return Reply { tag, result, model: None };
        }
        match self.refresh() {
            Ok(m) => Reply { tag, result, model: Some(m) },
            Err(e) => Reply { tag, result: Err(e), model: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_details_match_the_web_build() {
        let rec = |action: &str, details: &str| HistoryRecord {
            id: 1,
            action_type: action.into(),
            event_id: Some(1),
            shop_name: "S".into(),
            shop_color: "#000000".into(),
            notes: "n".into(),
            timestamp: "2026-10-18T14:23:43.175709".into(),
            details: Some(details.into()),
        };
        assert_eq!(detail_for(&rec("deleted", "Deleted (was pending)")).as_deref(), Some("Was pending"));
        assert_eq!(detail_for(&rec("deleted", "Shop deleted (was resolved)")).as_deref(), Some("With its shop"));
        assert_eq!(detail_for(&rec("updated", "Added update #2")).as_deref(), Some("Added update #2"));
        assert_eq!(detail_for(&rec("resolved", "Marked as resolved")), None);
    }
}
