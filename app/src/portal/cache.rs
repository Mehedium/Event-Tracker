//! `portal_cache.db`: the local copy of the portal's documents, the sync bookmarks and the
//! offline queue. A separate file so `tracker.db` stays exactly what the old app expects.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::fs::Doc;

pub struct Cache {
    c: Connection,
}

impl Cache {
    pub fn open(path: &Path) -> rusqlite::Result<Cache> {
        let c = Connection::open(path)?;
        // Wait out a lock instead of failing (another copy closing after an update).
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS docs (
                 coll TEXT NOT NULL, id TEXT NOT NULL, fields TEXT NOT NULL,
                 update_time TEXT NOT NULL DEFAULT '', pending INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (coll, id));
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS outbox (seq INTEGER PRIMARY KEY AUTOINCREMENT, op TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS seen_audit (id TEXT PRIMARY KEY, at INTEGER NOT NULL);",
        )?;
        Ok(Cache { c })
    }

    #[cfg(test)]
    pub fn in_memory() -> Cache {
        Cache::open(Path::new(":memory:")).expect("in-memory sqlite")
    }

    // ── Documents ──

    pub fn all(&self, coll: &str) -> Vec<(Doc, bool)> {
        let Ok(mut st) = self.c.prepare_cached("SELECT id, fields, update_time, pending FROM docs WHERE coll = ?1") else { return vec![] };
        st.query_map([coll], |r| {
            let fields: String = r.get(1)?;
            let fields: Map<String, Value> = serde_json::from_str(&fields).unwrap_or_default();
            Ok((Doc { id: r.get(0)?, fields, update_time: r.get(2)? }, r.get::<_, i64>(3)? != 0))
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn get(&self, coll: &str, id: &str) -> Option<(Doc, bool)> {
        self.c
            .query_row("SELECT fields, update_time, pending FROM docs WHERE coll = ?1 AND id = ?2", params![coll, id], |r| {
                let fields: String = r.get(0)?;
                Ok((Doc { id: id.to_string(), fields: serde_json::from_str(&fields).unwrap_or_default(), update_time: r.get(1)? }, r.get::<_, i64>(2)? != 0))
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn put(&self, coll: &str, d: &Doc, pending: bool) {
        let _ = self.c.execute(
            "INSERT INTO docs (coll, id, fields, update_time, pending) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(coll, id) DO UPDATE SET fields = excluded.fields, update_time = excluded.update_time, pending = excluded.pending",
            params![coll, d.id, Value::Object(d.fields.clone()).to_string(), d.update_time, pending as i64],
        );
    }

    pub fn remove(&self, coll: &str, id: &str) {
        let _ = self.c.execute("DELETE FROM docs WHERE coll = ?1 AND id = ?2", params![coll, id]);
    }

    /// Replace a whole collection (full sync). Unsent local changes are kept.
    pub fn replace_all(&mut self, coll: &str, docs: &[Doc]) {
        let Ok(tx) = self.c.transaction() else { return };
        let _ = tx.execute("DELETE FROM docs WHERE coll = ?1 AND pending = 0", [coll]);
        for d in docs {
            let _ = tx.execute(
                "INSERT INTO docs (coll, id, fields, update_time, pending) VALUES (?1, ?2, ?3, ?4, 0)
                 ON CONFLICT(coll, id) DO NOTHING",
                params![coll, d.id, Value::Object(d.fields.clone()).to_string(), d.update_time],
            );
        }
        let _ = tx.commit();
    }

    // ── Bookmarks ──

    pub fn meta(&self, key: &str) -> Option<String> {
        self.c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) {
        let _ = self.c.execute("INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value]);
    }

    pub fn meta_i64(&self, key: &str) -> Option<i64> {
        self.meta(key).and_then(|v| v.parse().ok())
    }

    /// Forget everything (another project, or a sign-out).
    pub fn wipe(&self) {
        let _ = self.c.execute_batch("DELETE FROM docs; DELETE FROM meta; DELETE FROM outbox; DELETE FROM seen_audit;");
    }

    // ── Audit rows already applied (de-duplication across the overlap window) ──

    pub fn seen(&self, id: &str) -> bool {
        self.c.query_row("SELECT 1 FROM seen_audit WHERE id = ?1", [id], |_| Ok(())).optional().ok().flatten().is_some()
    }

    pub fn mark_seen(&self, id: &str, at: i64) {
        let _ = self.c.execute("INSERT OR IGNORE INTO seen_audit (id, at) VALUES (?1, ?2)", params![id, at]);
    }

    pub fn prune_seen(&self, before: i64) {
        let _ = self.c.execute("DELETE FROM seen_audit WHERE at < ?1", [before]);
    }

    // ── Offline queue ──

    pub fn enqueue(&self, op: &Value) {
        let _ = self.c.execute("INSERT INTO outbox (op) VALUES (?1)", [op.to_string()]);
    }

    pub fn queue(&self) -> Vec<(i64, Value)> {
        let Ok(mut st) = self.c.prepare("SELECT seq, op FROM outbox ORDER BY seq") else { return vec![] };
        st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map(|rows| rows.filter_map(Result::ok).filter_map(|(s, o)| Some((s, serde_json::from_str(&o).ok()?))).collect())
            .unwrap_or_default()
    }

    pub fn dequeue(&self, seq: i64) {
        let _ = self.c.execute("DELETE FROM outbox WHERE seq = ?1", [seq]);
    }

    pub fn queued(&self) -> usize {
        self.c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(id: &str, sale: i64) -> Doc {
        Doc { id: id.into(), fields: json!({ "sale": sale }).as_object().unwrap().clone(), update_time: "t1".into() }
    }

    #[test]
    fn full_replace_keeps_unsent_changes() {
        let mut c = Cache::in_memory();
        c.put("sales", &doc("a", 1), false);
        c.put("sales", &doc("local", 5), true);
        c.replace_all("sales", &[doc("b", 2)]);
        let ids: Vec<String> = { let mut v: Vec<String> = c.all("sales").into_iter().map(|(d, _)| d.id).collect(); v.sort(); v };
        assert_eq!(ids, vec!["b", "local"]);
        assert!(c.get("sales", "local").unwrap().1);
    }

    #[test]
    fn queue_is_fifo() {
        let c = Cache::in_memory();
        c.enqueue(&json!({ "n": 1 }));
        c.enqueue(&json!({ "n": 2 }));
        let q = c.queue();
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].1["n"], 1);
        c.dequeue(q[0].0);
        assert_eq!(c.queued(), 1);
    }
}
