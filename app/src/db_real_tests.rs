//! Tests against copies of real databases written by the Python v1 app
//! (`tests/fixtures/legacy_*.db`), plus a large synthetic database for timing.
//! Every test works on its own copy; the fixtures are never opened in place.

use super::*;
use std::collections::BTreeMap;
use std::time::Instant;

const FIXTURES: [&str; 3] = ["legacy_portable.db", "legacy_single_exe.db", "legacy_source.db"];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name)
}

/// A fresh directory holding a copy of `name` as tracker.db.
fn copy_of(name: &str, tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("pmcet_real_{tag}_{}_{}", name.trim_end_matches(".db"), std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tracker.db");
    std::fs::copy(fixture(name), &path).unwrap();
    (dir, path)
}

type Rows = Vec<Vec<String>>;
/// id, datetime, notes, status, resolved_at, updated_at, shop_id
type RawEvent = (i64, String, String, String, Option<String>, Option<String>, i64);

/// Every row of `table` as text, in rowid order, read with a plain connection.
fn raw_rows(path: &Path, table: &str) -> Rows {
    let c = Connection::open(path).unwrap();
    let cols: Vec<String> = c.prepare(&format!("PRAGMA table_info({table})")).unwrap().query_map([], |r| r.get(1)).unwrap().map(Result::unwrap).collect();
    let sql = format!("SELECT {} FROM {table} ORDER BY rowid", cols.iter().map(|c| format!("quote({c})")).collect::<Vec<_>>().join(", "));
    let mut st = c.prepare(&sql).unwrap();
    let n = cols.len();
    st.query_map([], |r| (0..n).map(|i| r.get::<_, String>(i)).collect::<rusqlite::Result<Vec<_>>>()).unwrap().map(Result::unwrap).collect()
}

/// Column names per table.
fn columns(path: &Path) -> BTreeMap<String, Vec<String>> {
    let c = Connection::open(path).unwrap();
    let tables: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables
        .into_iter()
        .map(|t| {
            let cols = c.prepare(&format!("PRAGMA table_info({t})")).unwrap().query_map([], |r| r.get(1)).unwrap().map(Result::unwrap).collect();
            (t, cols)
        })
        .collect()
}

fn schema_sql(path: &Path) -> Vec<String> {
    let c = Connection::open(path).unwrap();
    let mut st = c.prepare("SELECT type || ' ' || name || ' ' || ifnull(sql, '') FROM sqlite_master ORDER BY type, name").unwrap();
    let rows = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    rows
}

#[test]
fn real_databases_open_without_changing_user_data() {
    for name in FIXTURES {
        let (dir, path) = copy_of(name, "open");
        let before_cols = columns(&path);
        let before: Vec<Rows> = ["shops", "events", "activity_history"].iter().map(|t| raw_rows(&path, t)).collect();
        assert!(!before[1].is_empty(), "{name} has events");

        let db = Db::open(&path).unwrap();
        let info = db.info().unwrap();
        assert_eq!(info.schema_version, SCHEMA_VERSION, "{name}: migrated to the current schema");
        drop(db);

        // Same rows, byte for byte (no in_progress rows in these files, so nothing is normalised).
        let after: Vec<Rows> = ["shops", "events", "activity_history"].iter().map(|t| raw_rows(&path, t)).collect();
        assert_eq!(before, after, "{name}: rows unchanged by opening");
        // Additive only: every old table and column is still there, in the same order.
        let after_cols = columns(&path);
        for (t, cols) in &before_cols {
            assert_eq!(after_cols.get(t), Some(cols), "{name}: table {t} kept as it was");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn reopening_is_idempotent() {
    let (dir, path) = copy_of(FIXTURES[0], "reopen");
    drop(Db::open(&path).unwrap());
    let first = schema_sql(&path);
    let rows = raw_rows(&path, "events");
    drop(Db::open(&path).unwrap());
    assert_eq!(schema_sql(&path), first);
    assert_eq!(raw_rows(&path, "events"), rows);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reads_match_the_raw_tables() {
    for name in FIXTURES {
        let (dir, path) = copy_of(name, "reads");
        let raw = Connection::open(&path).unwrap();
        let mut st = raw.prepare("SELECT id, datetime, notes, status, resolved_at, updated_at, shop_id FROM events").unwrap();
        let mut want: Vec<RawEvent> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).unwrap().map(Result::unwrap).collect();
        drop(st);
        drop(raw);
        let db = Db::open(&path).unwrap();
        let events = db.events().unwrap();
        // Newest first, like the Python and Tauri builds.
        assert!(events.windows(2).all(|w| w[0].datetime >= w[1].datetime), "{name}: newest first");
        let mut got: Vec<_> = events.iter().map(|e| (e.id, e.datetime.clone(), e.notes.clone(), e.status.clone(), e.resolved_at.clone(), e.updated_at.clone(), e.shop_id)).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want, "{name}: timestamps, notes and status come back unchanged");

        // Shop counts agree with the events.
        for s in db.shops().unwrap() {
            let n = events.iter().filter(|e| e.shop_id == s.id).count() as i64;
            assert_eq!(s.total_events, n, "{name}: count for {}", s.name);
        }
        // Both notes formats parse: plain text is one update at the event's time.
        for e in &events {
            let entries = parse_entries(&e.notes, &e.datetime);
            assert!(!entries.is_empty(), "{name}: event {} has updates", e.id);
            if !e.notes.trim_start().starts_with('[') {
                assert_eq!(entries, vec![Entry { text: e.notes.clone(), time: e.datetime.clone() }]);
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn edits_on_a_real_database_keep_the_notes_format() {
    let (dir, path) = copy_of(FIXTURES[0], "edits");
    let mut db = Db::open(&path).unwrap();
    let events = db.events().unwrap();
    let plain = events.iter().find(|e| !e.notes.starts_with('[')).expect("a plain-text row").clone();
    let json = events.iter().find(|e| e.notes.starts_with('[')).expect("a JSON row").clone();

    // A plain row becomes a JSON list whose first item keeps the event's own time.
    db.add_entry(plain.id, "দ্বিতীয় আপডেট").unwrap();
    let notes = db.event(plain.id).unwrap().notes;
    let v: serde_json::Value = serde_json::from_str(&notes).unwrap();
    assert_eq!(v[0]["text"], plain.notes.as_str());
    assert_eq!(v[0]["time"], plain.datetime.as_str());
    assert_eq!(v[1]["text"], "দ্বিতীয় আপডেট");
    assert!(chrono::NaiveDateTime::parse_from_str(v[1]["time"].as_str().unwrap(), "%Y-%m-%dT%H:%M:%S%.6f").is_ok(), "Python isoformat time");
    assert!(db.event(plain.id).unwrap().updated_at.is_some());

    // Editing one update leaves the others' text and times alone.
    let before = parse_entries(&json.notes, &json.datetime);
    db.edit_entry(json.id, 0, "edited").unwrap();
    let after = parse_entries(&db.event(json.id).unwrap().notes, &json.datetime);
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0].text, "edited");
    assert_eq!(after[0].time, before[0].time);
    assert_eq!(after[1..], before[1..]);

    // History rows use the same action names and details as v1/v2.
    let h = db.history().unwrap();
    assert_eq!(h[0].action_type, "updated");
    assert_eq!(h[0].details.as_deref(), Some("Edited update #1"));
    assert_eq!(h[1].details.as_deref(), Some("Added update #2"));

    // Resolve and undo restore the row exactly.
    let raw_before = raw_rows(&path, "events");
    let hid = db.set_status(json.id, "resolved").unwrap();
    db.undo_status(json.id, "pending", hid).unwrap();
    drop(db);
    let raw_after = raw_rows(&path, "events");
    let row = |rows: &Rows| rows.iter().find(|r| r[0] == json.id.to_string()).unwrap().clone();
    let (b, a) = (row(&raw_before), row(&raw_after));
    assert_eq!(a[..5], b[..5], "id, datetime, shop, notes, status restored");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exports_imports_backups_and_restores_real_data() {
    let (dir, path) = copy_of(FIXTURES[0], "data");
    let mut db = Db::open(&path).unwrap();
    let events = db.events().unwrap();

    // CSV: header and one line per event.
    let csv = dir.join("out.csv");
    db.export_csv(&csv).unwrap();
    let mut rd = csv::Reader::from_path(&csv).unwrap();
    assert_eq!(rd.records().count(), events.len());

    // JSON round trip into an empty database brings every event and timestamp over.
    let json = dir.join("out.json");
    db.export_json(&json).unwrap();
    assert_eq!(db.import_json(&json).unwrap(), 0, "importing into the same data adds nothing");
    let fresh_dir = dir.join("fresh");
    std::fs::create_dir_all(&fresh_dir).unwrap();
    let mut fresh = Db::open(&fresh_dir.join("tracker.db")).unwrap();
    assert_eq!(fresh.import_json(&json).unwrap(), events.len());
    let key = |e: &Event| (e.datetime.clone(), e.shop_name.to_lowercase(), e.notes.clone(), e.status.clone());
    let mut a: Vec<_> = events.iter().map(key).collect();
    let mut b: Vec<_> = fresh.events().unwrap().iter().map(key).collect();
    a.sort();
    b.sort();
    assert_eq!(a, b);

    // Backup is a consistent copy; restore keeps a safety copy of what it replaced.
    let bak = dir.join("backup.db");
    db.backup_to(&bak).unwrap();
    assert_eq!(raw_rows(&bak, "events"), raw_rows(&path, "events"));
    let backups = dir.join("backups");
    let safety = fresh.restore_from(&bak, &backups).unwrap();
    assert!(safety.exists() && safety.starts_with(&backups));
    assert_eq!(raw_rows(&safety, "events").len(), events.len(), "safety copy holds the replaced data");
    assert_eq!(fresh.events().unwrap().len(), events.len());

    // The pre-update backup carries the version in its name and opens as a database.
    let pre = db.prepare_for_update(&backups, "2.0.1").unwrap();
    assert!(pre.file_name().unwrap().to_string_lossy().contains("2.0.1"));
    assert_eq!(Db::open(&pre).unwrap().events().unwrap().len(), events.len());
    let _ = std::fs::remove_dir_all(dir);
}

/// Builds a big database the way the app stores data, then times the paths that run at
/// startup and after every change. Bounds are generous so a slow CI runner still passes;
/// the timings are printed (`cargo test -- --nocapture`).
#[test]
fn large_database_stays_fast() {
    const N: i64 = 50_000;
    let dir = std::env::temp_dir().join(format!("pmcet_large_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tracker.db");
    {
        let mut db = Db::open(&path).unwrap();
        let shops: Vec<i64> = (0..40).map(|i| db.add_shop(&format!("Shop {i}"), None).unwrap()).collect();
        let tx = db.conn.transaction().unwrap();
        {
            let mut ins = tx.prepare("INSERT INTO events (datetime, shop_id, notes, status, resolved_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL)").unwrap();
            let mut hist = tx.prepare("INSERT INTO activity_history (action_type, event_id, shop_name, shop_color, notes, timestamp, details) VALUES ('resolved', ?1, 'Shop', '#1D4ED8', 'n', ?2, 'Marked as resolved')").unwrap();
            let base = chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
            for i in 0..N {
                let t = (base + chrono::Duration::minutes(i * 7)).format("%Y-%m-%dT%H:%M:%S%.6f").to_string();
                let notes = if i % 3 == 0 {
                    format!("Plain note {i} — প্রিন্টার ঠিক করা")
                } else {
                    let items: Vec<Entry> = (0..(i % 5 + 1)).map(|k| Entry { text: format!("Update {k} for {i}\nsecond line"), time: t.clone() }).collect();
                    entries_to_notes(&items)
                };
                let resolved = i % 4 == 0;
                ins.execute(params![t, shops[(i % 40) as usize], notes, if resolved { "resolved" } else { "pending" }, resolved.then(|| t.clone())]).unwrap();
                if i % 10 == 0 {
                    hist.execute(params![i + 1, t]).unwrap();
                }
            }
        }
        tx.commit().unwrap();
    }

    let t0 = Instant::now();
    let db = Db::open(&path).unwrap();
    let open = t0.elapsed();
    let t1 = Instant::now();
    let events = db.events().unwrap();
    let shops = db.shops().unwrap();
    let read = t1.elapsed();
    let t2 = Instant::now();
    let parsed: usize = events.iter().map(|e| parse_entries(&e.notes, &e.datetime).len()).sum();
    let parse = t2.elapsed();
    let t3 = Instant::now();
    let history = db.history().unwrap();
    let hist = t3.elapsed();
    println!("large db ({N} events): open {open:?}, events+shops {read:?}, parse notes {parse:?}, history {hist:?} ({} rows)", history.len());

    assert_eq!(events.len() as i64, N);
    assert_eq!(shops.len(), 40, "only the shops it created (no defaults)");
    assert!(parsed as i64 > N);
    let budget = std::time::Duration::from_secs(if cfg!(debug_assertions) { 20 } else { 5 });
    assert!(open + read + parse + hist < budget, "too slow: {:?}", open + read + parse + hist);
    let _ = std::fs::remove_dir_all(dir);
}
