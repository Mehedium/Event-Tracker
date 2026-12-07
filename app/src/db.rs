//! SQLite storage. The schema, file name and value formats are identical to the Python
//! version (tracker.db, WAL mode), so an existing database opens as it is.
//!
//! Rules for future changes: bump `SCHEMA_VERSION` and add an `if version < N` block to
//! `migrate` that only adds (ALTER TABLE ... ADD COLUMN, CREATE TABLE IF NOT EXISTS).
//! Never drop or rebuild a table that holds user data.

use std::path::{Path, PathBuf};

use chrono::{Duration, Local};
use rusqlite::{params, Connection, OptionalExtension, Row, MAIN_DB};
use serde::{Deserialize, Serialize};

pub type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub const SCHEMA_VERSION: i64 = 1;
const HISTORY_DAYS: i64 = 60;
const KEEP_UPDATE_BACKUPS: usize = 10;

/// 20 high-contrast badge colours; new shops take the first unused one.
pub const PALETTE: [&str; 20] = [
    "#1D4ED8", "#DC2626", "#047857", "#6D28D9", "#C2410C", "#0F766E", "#BE185D", "#4338CA", "#0369A1", "#15803D",
    "#78350F", "#581C87", "#9F1239", "#334155", "#065F46", "#92400E", "#831843", "#1E40AF", "#3F6212", "#5B21B6",
];

/// Local time in Python's `datetime.now().isoformat()` format, which every stored value uses.
pub fn now() -> String {
    Local::now().naive_local().format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
}

#[derive(Serialize, Clone, Debug)]
pub struct Shop {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub created_at: String,
    pub total_events: i64,
    pub pending_events: i64,
    pub last_event_at: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Event {
    pub id: i64,
    pub datetime: String,
    pub notes: String,
    pub status: String,
    pub resolved_at: Option<String>,
    pub updated_at: Option<String>,
    pub shop_id: i64,
    pub shop_name: String,
    pub shop_color: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct HistoryRecord {
    pub id: i64,
    pub action_type: String,
    pub event_id: Option<i64>,
    pub shop_name: String,
    pub shop_color: String,
    pub notes: String,
    pub timestamp: String,
    pub details: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Snapshot {
    pub events: Vec<Event>,
    pub shops: Vec<Shop>,
}

#[derive(Serialize, Clone, Debug)]
pub struct DbInfo {
    pub path: String,
    pub size_bytes: u64,
    pub events: i64,
    pub shops: i64,
    pub history: i64,
    pub schema_version: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub text: String,
    pub time: String,
}

/// An incident's updates. `notes` holds either plain text (one entry) or a JSON array of
/// `{text, time}` (older rows may hold bare strings).
pub fn parse_entries(notes: &str, default_time: &str) -> Vec<Entry> {
    let t = notes.trim();
    if t.is_empty() {
        return vec![];
    }
    if t.starts_with('[') && t.ends_with(']') {
        if let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(t) {
            if !items.is_empty() {
                return items
                    .into_iter()
                    .map(|v| match v {
                        serde_json::Value::String(s) => Entry { text: s, time: default_time.into() },
                        serde_json::Value::Object(o) => Entry {
                            text: o.get("text").and_then(|x| x.as_str()).unwrap_or_default().into(),
                            time: o.get("time").and_then(|x| x.as_str()).unwrap_or(default_time).into(),
                        },
                        other => Entry { text: other.to_string(), time: default_time.into() },
                    })
                    .collect();
            }
        }
    }
    vec![Entry { text: notes.into(), time: default_time.into() }]
}

fn entries_to_notes(entries: &[Entry]) -> String {
    if entries.is_empty() {
        String::new()
    } else {
        serde_json::to_string(entries).unwrap_or_default()
    }
}

fn shop_row(r: &Row) -> rusqlite::Result<Shop> {
    Ok(Shop {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        created_at: r.get(3)?,
        total_events: r.get(4)?,
        pending_events: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
        last_event_at: r.get(6)?,
    })
}

const EVENT_SELECT: &str = "SELECT e.id, e.datetime, e.notes, e.status, e.resolved_at, e.updated_at,
    s.id, s.name, s.color FROM events e JOIN shops s ON e.shop_id = s.id";

fn event_row(r: &Row) -> rusqlite::Result<Event> {
    Ok(Event {
        id: r.get(0)?,
        datetime: r.get(1)?,
        notes: r.get(2)?,
        status: r.get(3)?,
        resolved_at: r.get(4)?,
        updated_at: r.get(5)?,
        shop_id: r.get(6)?,
        shop_name: r.get(7)?,
        shop_color: r.get(8)?,
    })
}

pub struct Db {
    conn: Connection,
    path: PathBuf,
}

impl Db {
    pub fn open(path: &Path) -> R<Db> {
        let conn = Connection::open(path).map_err(err)?;
        configure(&conn)?;
        let mut db = Db { conn, path: path.to_path_buf() };
        db.init()?;
        Ok(db)
    }

    fn init(&mut self) -> R<()> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS shops (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT UNIQUE NOT NULL COLLATE NOCASE,
                    color TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS events (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    datetime TEXT NOT NULL,
                    shop_id INTEGER NOT NULL,
                    notes TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'pending',
                    resolved_at TEXT,
                    updated_at TEXT,
                    FOREIGN KEY (shop_id) REFERENCES shops(id) ON DELETE RESTRICT
                );
                CREATE INDEX IF NOT EXISTS idx_events_shop ON events(shop_id);
                CREATE INDEX IF NOT EXISTS idx_events_status ON events(status);
                CREATE INDEX IF NOT EXISTS idx_events_datetime ON events(datetime DESC);
                CREATE TABLE IF NOT EXISTS activity_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    action_type TEXT NOT NULL,
                    event_id INTEGER,
                    shop_name TEXT NOT NULL,
                    shop_color TEXT NOT NULL,
                    notes TEXT NOT NULL,
                    timestamp TEXT NOT NULL,
                    details TEXT
                );
                CREATE INDEX IF NOT EXISTS idx_history_timestamp ON activity_history(timestamp DESC);
                CREATE INDEX IF NOT EXISTS idx_history_action ON activity_history(action_type);",
            )
            .map_err(err)?;
        // New databases start with no shops; existing ones keep theirs.
        self.conn.execute("UPDATE events SET status = 'pending' WHERE status = 'in_progress'", []).map_err(err)?;
        self.migrate()
    }

    fn migrate(&mut self) -> R<()> {
        let version: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(err)?;
        if version < 1 {
            // v1: the baseline tables created in init().
            self.conn.execute_batch("PRAGMA user_version = 1").map_err(err)?;
        }
        // Future: if version < 2 { additive changes only; PRAGMA user_version = 2 }
        if version > SCHEMA_VERSION {
            log::warn!("database schema {version} is newer than this app's {SCHEMA_VERSION}");
        }
        Ok(())
    }

    // ── Reads ────────────────────────────────────────────────────────────

    pub fn shops(&self) -> R<Vec<Shop>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT s.id, s.name, s.color, s.created_at, COUNT(e.id),
                        SUM(CASE WHEN e.status = 'pending' THEN 1 ELSE 0 END), MAX(e.datetime)
                 FROM shops s LEFT JOIN events e ON s.id = e.shop_id
                 GROUP BY s.id ORDER BY s.name COLLATE NOCASE ASC",
            )
            .map_err(err)?;
        let rows = st.query_map([], shop_row).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn events(&self) -> R<Vec<Event>> {
        let mut st = self.conn.prepare(&format!("{EVENT_SELECT} ORDER BY e.datetime DESC")).map_err(err)?;
        let rows = st.query_map([], event_row).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn snapshot(&self) -> R<Snapshot> {
        Ok(Snapshot { events: self.events()?, shops: self.shops()? })
    }

    fn event(&self, id: i64) -> R<Event> {
        self.conn
            .query_row(&format!("{EVENT_SELECT} WHERE e.id = ?1"), [id], event_row)
            .optional()
            .map_err(err)?
            .ok_or_else(|| "That entry no longer exists.".to_string())
    }

    pub fn history(&self) -> R<Vec<HistoryRecord>> {
        self.prune_history()?;
        let mut st = self
            .conn
            .prepare(
                "SELECT id, action_type, event_id, shop_name, shop_color, notes, timestamp, details
                 FROM activity_history ORDER BY timestamp DESC LIMIT 1000",
            )
            .map_err(err)?;
        let rows = st
            .query_map([], |r| {
                Ok(HistoryRecord {
                    id: r.get(0)?,
                    action_type: r.get(1)?,
                    event_id: r.get(2)?,
                    shop_name: r.get(3)?,
                    shop_color: r.get(4)?,
                    notes: r.get(5)?,
                    timestamp: r.get(6)?,
                    details: r.get(7)?,
                })
            })
            .map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn info(&self) -> R<DbInfo> {
        let count = |t: &str| -> R<i64> { self.conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).map_err(err) };
        Ok(DbInfo {
            path: self.path.display().to_string(),
            size_bytes: std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0),
            events: count("events")?,
            shops: count("shops")?,
            history: count("activity_history")?,
            schema_version: self.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(err)?,
        })
    }

    // ── History log ──────────────────────────────────────────────────────

    fn prune_history(&self) -> R<()> {
        let cutoff = (Local::now().naive_local() - Duration::days(HISTORY_DAYS)).format("%Y-%m-%dT%H:%M:%S%.6f").to_string();
        self.conn.execute("DELETE FROM activity_history WHERE timestamp < ?1", [cutoff]).map_err(err)?;
        Ok(())
    }

    fn log(conn: &Connection, action: &str, ev: &Event, notes: &str, details: &str) -> R<i64> {
        conn.execute(
            "INSERT INTO activity_history (action_type, event_id, shop_name, shop_color, notes, timestamp, details)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![action, ev.id, ev.shop_name, ev.shop_color, notes, now(), details],
        )
        .map_err(err)?;
        Ok(conn.last_insert_rowid())
    }

    // ── Shops ────────────────────────────────────────────────────────────

    fn next_color(conn: &Connection) -> R<String> {
        let mut st = conn.prepare("SELECT UPPER(color) FROM shops").map_err(err)?;
        let used: Vec<String> = st.query_map([], |r| r.get(0)).map_err(err)?.filter_map(Result::ok).collect();
        if let Some(c) = PALETTE.iter().find(|c| !used.contains(&c.to_string())) {
            return Ok(c.to_string());
        }
        Ok(PALETTE[used.len() % PALETTE.len()].to_string())
    }

    /// The shop with this name (any case), created if it doesn't exist.
    fn shop_id(conn: &Connection, name: &str) -> R<i64> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Pick a shop.".into());
        }
        if let Some(id) = conn.query_row("SELECT id FROM shops WHERE name = ?1", [name], |r| r.get(0)).optional().map_err(err)? {
            return Ok(id);
        }
        let color = Self::next_color(conn)?;
        conn.execute("INSERT INTO shops (name, color, created_at) VALUES (?1, ?2, ?3)", params![name, color, now()]).map_err(err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn add_shop(&mut self, name: &str, color: Option<&str>) -> R<i64> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Shop name can't be empty.".into());
        }
        let exists: Option<i64> = self.conn.query_row("SELECT id FROM shops WHERE name = ?1", [name], |r| r.get(0)).optional().map_err(err)?;
        if exists.is_some() {
            return Err(format!("“{name}” already exists."));
        }
        let color = match color {
            Some(c) if valid_hex(c) => c.to_string(),
            _ => Self::next_color(&self.conn)?,
        };
        self.conn.execute("INSERT INTO shops (name, color, created_at) VALUES (?1, ?2, ?3)", params![name, color, now()]).map_err(err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_shop(&mut self, id: i64, name: &str, color: &str) -> R<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Shop name can't be empty.".into());
        }
        if !valid_hex(color) {
            return Err("That colour isn't valid.".into());
        }
        let clash: Option<i64> =
            self.conn.query_row("SELECT id FROM shops WHERE name = ?1 AND id != ?2", params![name, id], |r| r.get(0)).optional().map_err(err)?;
        if clash.is_some() {
            return Err(format!("“{name}” already exists."));
        }
        self.conn.execute("UPDATE shops SET name = ?1, color = ?2 WHERE id = ?3", params![name, color, id]).map_err(err)?;
        Ok(())
    }

    /// Deletes a shop and its entries; every entry is written to the history first.
    pub fn delete_shop(&mut self, id: i64) -> R<()> {
        let tx = self.conn.transaction().map_err(err)?;
        let events: Vec<Event> = {
            let mut st = tx.prepare(&format!("{EVENT_SELECT} WHERE e.shop_id = ?1")).map_err(err)?;
            let rows = st.query_map([id], event_row).map_err(err)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)?
        };
        for ev in &events {
            Self::log(&tx, "deleted", ev, &ev.notes, &format!("Shop deleted (was {})", ev.status))?;
        }
        tx.execute("DELETE FROM events WHERE shop_id = ?1", [id]).map_err(err)?;
        tx.execute("DELETE FROM shops WHERE id = ?1", [id]).map_err(err)?;
        tx.commit().map_err(err)
    }

    // ── Events ───────────────────────────────────────────────────────────

    pub fn add_event(&mut self, shop: &str, notes: &str) -> R<i64> {
        let notes = notes.trim();
        if notes.is_empty() {
            return Err("Write a note first.".into());
        }
        let tx = self.conn.transaction().map_err(err)?;
        let shop_id = Self::shop_id(&tx, shop)?;
        let dt = now();
        tx.execute(
            "INSERT INTO events (datetime, shop_id, notes, status, resolved_at, updated_at) VALUES (?1, ?2, ?3, 'pending', NULL, ?1)",
            params![dt, shop_id, notes],
        )
        .map_err(err)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(err)?;
        Ok(id)
    }

    pub fn change_shop(&mut self, id: i64, shop: &str) -> R<()> {
        let tx = self.conn.transaction().map_err(err)?;
        let shop_id = Self::shop_id(&tx, shop)?;
        tx.execute("UPDATE events SET shop_id = ?1, updated_at = ?2 WHERE id = ?3", params![shop_id, now(), id]).map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Sets pending/resolved; returns the history record it wrote, if the status changed.
    #[cfg(test)]
    pub fn set_status(&mut self, id: i64, status: &str) -> R<Option<i64>> {
        Ok(self.set_status_many(&[id], status)?.into_iter().next())
    }

    pub fn set_status_many(&mut self, ids: &[i64], status: &str) -> R<Vec<i64>> {
        if status != "pending" && status != "resolved" {
            return Err("Unknown status.".into());
        }
        let tx = self.conn.transaction().map_err(err)?;
        let mut logged = vec![];
        for &id in ids {
            let ev = match tx.query_row(&format!("{EVENT_SELECT} WHERE e.id = ?1"), [id], event_row).optional().map_err(err)? {
                Some(ev) => ev,
                None => continue,
            };
            if ev.status == status {
                continue;
            }
            let at = now();
            let (action, detail, resolved_at) = if status == "resolved" {
                ("resolved", "Marked as resolved", Some(at.clone()))
            } else {
                ("reopened", "Reopened", None)
            };
            logged.push(Self::log(&tx, action, &ev, &ev.notes, detail)?);
            tx.execute(
                "UPDATE events SET status = ?1, resolved_at = ?2, updated_at = ?3 WHERE id = ?4",
                params![status, resolved_at, at, id],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)?;
        Ok(logged)
    }

    /// Takes back a status change: restores the old status and removes its history record.
    pub fn undo_status(&mut self, id: i64, status: &str, history_id: Option<i64>) -> R<()> {
        let tx = self.conn.transaction().map_err(err)?;
        let resolved_at = if status == "resolved" { Some(now()) } else { None };
        tx.execute("UPDATE events SET status = ?1, resolved_at = ?2, updated_at = ?3 WHERE id = ?4", params![status, resolved_at, now(), id])
            .map_err(err)?;
        if let Some(h) = history_id {
            tx.execute("DELETE FROM activity_history WHERE id = ?1 AND event_id = ?2", params![h, id]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn delete_events(&mut self, ids: &[i64]) -> R<usize> {
        let tx = self.conn.transaction().map_err(err)?;
        let mut n = 0;
        for &id in ids {
            if let Some(ev) = tx.query_row(&format!("{EVENT_SELECT} WHERE e.id = ?1"), [id], event_row).optional().map_err(err)? {
                Self::log(&tx, "deleted", &ev, &ev.notes, &format!("Deleted (was {})", ev.status))?;
                n += tx.execute("DELETE FROM events WHERE id = ?1", [id]).map_err(err)?;
            }
        }
        tx.commit().map_err(err)?;
        Ok(n)
    }

    fn write_entries(&mut self, ev: &Event, entries: &[Entry], logged_text: &str, detail: &str) -> R<()> {
        let tx = self.conn.transaction().map_err(err)?;
        tx.execute("UPDATE events SET notes = ?1, updated_at = ?2 WHERE id = ?3", params![entries_to_notes(entries), now(), ev.id])
            .map_err(err)?;
        Self::log(&tx, "updated", ev, logged_text, detail)?;
        tx.commit().map_err(err)
    }

    pub fn add_entry(&mut self, id: i64, text: &str) -> R<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Write an update first.".into());
        }
        let ev = self.event(id)?;
        let mut entries = parse_entries(&ev.notes, &ev.datetime);
        entries.push(Entry { text: text.into(), time: now() });
        let detail = format!("Added update #{}", entries.len());
        self.write_entries(&ev, &entries, text, &detail)
    }

    pub fn edit_entry(&mut self, id: i64, index: usize, text: &str) -> R<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err("An update can't be empty.".into());
        }
        let ev = self.event(id)?;
        let mut entries = parse_entries(&ev.notes, &ev.datetime);
        let entry = entries.get_mut(index).ok_or("That update no longer exists.")?;
        if entry.text == text {
            return Ok(());
        }
        entry.text = text.into();
        self.write_entries(&ev, &entries, text, &format!("Edited update #{}", index + 1))
    }

    pub fn delete_entry(&mut self, id: i64, index: usize) -> R<()> {
        let ev = self.event(id)?;
        let mut entries = parse_entries(&ev.notes, &ev.datetime);
        if index >= entries.len() {
            return Err("That update no longer exists.".into());
        }
        let removed = entries.remove(index);
        self.write_entries(&ev, &entries, &removed.text, &format!("Deleted update #{}", index + 1))
    }

    // ── Export, import, backup ───────────────────────────────────────────

    pub fn export_csv(&self, path: &Path) -> R<()> {
        let mut events = self.events()?;
        events.reverse();
        let mut w = csv::Writer::from_path(path).map_err(err)?;
        w.write_record(["ID", "Date/Time", "Shop", "Notes", "Status", "Resolved At"]).map_err(err)?;
        for e in events {
            let notes = parse_entries(&e.notes, &e.datetime).into_iter().map(|x| x.text).collect::<Vec<_>>().join(" | ");
            w.write_record([e.id.to_string(), e.datetime, e.shop_name, notes, e.status, e.resolved_at.unwrap_or_default()]).map_err(err)?;
        }
        w.flush().map_err(err)
    }

    pub fn export_json(&self, path: &Path) -> R<()> {
        let shops: Vec<_> = self
            .shops()?
            .into_iter()
            .map(|s| serde_json::json!({"id": s.id, "name": s.name, "color": s.color, "created_at": s.created_at}))
            .collect();
        let events: Vec<_> = self
            .events()?
            .into_iter()
            .map(|e| {
                serde_json::json!({"id": e.id, "datetime": e.datetime, "shop": e.shop_name, "notes": e.notes,
                    "status": e.status, "resolved_at": e.resolved_at})
            })
            .collect();
        let payload = serde_json::json!({"version": "2.0", "exported_at": now(), "shops": shops, "events": events});
        std::fs::write(path, serde_json::to_string_pretty(&payload).map_err(err)?).map_err(err)
    }

    /// Imports a JSON export (this app's, or the old `tracker_data.json`), skipping rows
    /// that already exist. Returns how many entries were added.
    pub fn import_json(&mut self, path: &Path) -> R<usize> {
        let raw = std::fs::read_to_string(path).map_err(err)?;
        let data: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_| "That file isn't a valid JSON export.")?;
        let tx = self.conn.transaction().map_err(err)?;
        let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        for shop in data.get("shops").and_then(|x| x.as_array()).into_iter().flatten() {
            let (name, color) = match shop {
                serde_json::Value::String(n) => (n.clone(), None),
                o => (s(o, "name").unwrap_or_default(), s(o, "color")),
            };
            let name = name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            let found: Option<i64> = tx.query_row("SELECT id FROM shops WHERE name = ?1", [&name], |r| r.get(0)).optional().map_err(err)?;
            if found.is_none() {
                let color = color.filter(|c| valid_hex(c)).map(Ok).unwrap_or_else(|| Self::next_color(&tx))?;
                tx.execute("INSERT INTO shops (name, color, created_at) VALUES (?1, ?2, ?3)", params![name, color, now()]).map_err(err)?;
            }
        }
        let rows = data.get("events").or_else(|| data.get("entries")).and_then(|x| x.as_array()).cloned().unwrap_or_default();
        let mut added = 0;
        for row in rows {
            let shop = s(&row, "shop").unwrap_or_default();
            if shop.trim().is_empty() {
                continue;
            }
            let shop_id = Self::shop_id(&tx, &shop)?;
            let dt = s(&row, "datetime").unwrap_or_else(now);
            let notes = s(&row, "notes").unwrap_or_default().trim().to_string();
            let resolved = s(&row, "status").map(|x| x == "resolved").unwrap_or(false) || row.get("resolved").and_then(|x| x.as_bool()).unwrap_or(false);
            let status = if resolved { "resolved" } else { "pending" };
            let resolved_at = if resolved { Some(s(&row, "resolved_at").unwrap_or_else(|| dt.clone())) } else { None };
            let exists: Option<i64> = tx
                .query_row("SELECT id FROM events WHERE shop_id = ?1 AND notes = ?2 AND datetime = ?3", params![shop_id, notes, dt], |r| r.get(0))
                .optional()
                .map_err(err)?;
            if exists.is_none() {
                tx.execute(
                    "INSERT INTO events (datetime, shop_id, notes, status, resolved_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1)",
                    params![dt, shop_id, notes, status, resolved_at],
                )
                .map_err(err)?;
                added += 1;
            }
        }
        tx.commit().map_err(err)?;
        Ok(added)
    }

    /// A consistent copy of the whole database (SQLite online backup).
    pub fn backup_to(&self, dest: &Path) -> R<()> {
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        if dest.exists() {
            std::fs::remove_file(dest).map_err(err)?;
        }
        self.conn.backup(MAIN_DB, dest, None).map_err(err)
    }

    /// Replaces the current data with a backup file, after saving the current data to
    /// `backups/`. Returns the path of that safety copy.
    pub fn restore_from(&mut self, src: &Path, backups: &Path) -> R<PathBuf> {
        {
            let probe = Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "That file isn't a database.")?;
            let ok: i64 = probe
                .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('events', 'shops')", [], |r| r.get(0))
                .map_err(|_| "That file isn't an Event Tracker database.")?;
            if ok < 2 {
                return Err("That file isn't an Event Tracker database.".into());
            }
        }
        let safety = backups.join(format!("tracker_before_restore_{}.db", Local::now().format("%Y%m%d_%H%M%S")));
        self.backup_to(&safety)?;
        self.conn.restore(MAIN_DB, src, None::<fn(rusqlite::backup::Progress)>).map_err(err)?;
        self.init()?;
        Ok(safety)
    }

    /// Before an update: flush the WAL into tracker.db and write
    /// `backups/tracker_pre_update_v<version>_<time>.db`, keeping the newest 10.
    pub fn prepare_for_update(&self, backups: &Path, version: &str) -> R<PathBuf> {
        self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).map_err(err)?;
        let dest = backups.join(format!("tracker_pre_update_v{}_{}.db", version, Local::now().format("%Y%m%d_%H%M%S")));
        self.backup_to(&dest)?;
        if let Ok(dir) = std::fs::read_dir(backups) {
            let mut auto: Vec<_> = dir
                .filter_map(Result::ok)
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.starts_with("tracker_pre_update_") && n.ends_with(".db")
                })
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            auto.sort_by_key(|e| std::cmp::Reverse(e.0));
            for (_, p) in auto.into_iter().skip(KEEP_UPDATE_BACKUPS) {
                let _ = std::fs::remove_file(p);
            }
        }
        Ok(dest)
    }

    pub fn checkpoint(&self) {
        let _ = self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
}

fn configure(conn: &Connection) -> R<()> {
    conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())).map_err(err)?;
    conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;").map_err(err)
}

fn valid_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> (Db, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pmcet_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tracker.db");
        (Db::open(&path).unwrap(), dir)
    }

    #[test]
    fn parses_every_legacy_notes_shape() {
        assert_eq!(parse_entries("", "t"), vec![]);
        assert_eq!(parse_entries("plain", "t"), vec![Entry { text: "plain".into(), time: "t".into() }]);
        let j = r#"[{"text": "a", "time": "1"}, "b", {"text": "c"}]"#;
        let e = parse_entries(j, "t");
        assert_eq!(e.len(), 3);
        assert_eq!(e[1], Entry { text: "b".into(), time: "t".into() });
        assert_eq!(e[2].time, "t");
        assert_eq!(parse_entries("[not json]", "t")[0].text, "[not json]");
    }

    #[test]
    fn entries_round_trip_and_history() {
        let (mut db, dir) = temp_db("entries");
        let id = db.add_event("New Shop", "first").unwrap();
        db.add_entry(id, "second বাংলা").unwrap();
        db.edit_entry(id, 0, "first edited").unwrap();
        let ev = db.event(id).unwrap();
        let e = parse_entries(&ev.notes, &ev.datetime);
        assert_eq!(e.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["first edited", "second বাংলা"]);
        db.delete_entry(id, 0).unwrap();
        db.delete_entry(id, 0).unwrap();
        assert_eq!(db.event(id).unwrap().notes, "");
        db.add_entry(id, "again").unwrap();
        assert_eq!(parse_entries(&db.event(id).unwrap().notes, "").len(), 1);

        let h = db.set_status(id, "resolved").unwrap();
        assert!(h.is_some());
        assert_eq!(db.set_status(id, "resolved").unwrap(), None);
        db.undo_status(id, "pending", h).unwrap();
        assert_eq!(db.event(id).unwrap().status, "pending");
        assert!(db.history().unwrap().iter().all(|r| r.action_type != "resolved"));

        assert_eq!(db.delete_events(&[id]).unwrap(), 1);
        assert_eq!(db.history().unwrap()[0].action_type, "deleted");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn new_database_has_no_shops() {
        let (db, dir) = temp_db("noshops");
        assert!(db.shops().unwrap().is_empty());
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn json_export_import_and_restore() {
        let (mut db, dir) = temp_db("json");
        db.add_event("Shop A", "a").unwrap();
        db.add_event("Other", "b").unwrap();
        let json = dir.join("x.json");
        db.export_json(&json).unwrap();
        assert_eq!(db.import_json(&json).unwrap(), 0, "no duplicates");
        let (mut db2, dir2) = temp_db("json2");
        assert_eq!(db2.import_json(&json).unwrap(), 2);

        let bak = dir.join("b.db");
        db.backup_to(&bak).unwrap();
        db2.restore_from(&bak, &dir2.join("backups")).unwrap();
        assert_eq!(db2.events().unwrap().len(), 2);
        assert!(std::fs::read_dir(dir2.join("backups")).unwrap().count() == 1);
        db.export_csv(&dir.join("x.csv")).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    #[test]
    fn opens_legacy_python_database() {
        // A copy of a real v1.0 database: PMCET_LEGACY_DB, or the bundled fixture.
        let src = std::env::var_os("PMCET_LEGACY_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy_portable.db"));
        let dir = std::env::temp_dir().join(format!("pmcet_legacy_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tracker.db");
        std::fs::copy(src, &path).unwrap();
        let mut db = Db::open(&path).unwrap();
        let before = db.events().unwrap();
        assert!(!before.is_empty());
        assert_eq!(db.info().unwrap().schema_version, 1);
        let backup = db.prepare_for_update(&dir.join("backups"), "2.0.0").unwrap();
        let copy = Db::open(&backup).unwrap();
        assert_eq!(copy.events().unwrap().len(), before.len());
        let id = before[0].id;
        db.add_entry(id, "from rust").unwrap();
        assert_eq!(parse_entries(&db.event(id).unwrap().notes, "").last().unwrap().text, "from rust");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
#[path = "db_real_tests.rs"]
mod real_tests;
