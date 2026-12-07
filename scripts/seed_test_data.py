"""Builds a placeholder tracker.db for manual testing.

    python scripts/seed_test_data.py              # ~300 entries  -> test-data/tracker.db
    python scripts/seed_test_data.py --stress     # ~5000 entries -> test-data-stress/tracker.db

Open the app on it without touching the real database:

    $env:PMCET_DATA_DIR = "<folder>"; & app/target/release/EventTracker.exe

Same schema, timestamp format and notes JSON as app/src/db.rs. The data is fake.
"""

import argparse
import json
import random
import sqlite3
from datetime import datetime, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

SCHEMA = """
CREATE TABLE shops (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL COLLATE NOCASE,
    color TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    datetime TEXT NOT NULL,
    shop_id INTEGER NOT NULL,
    notes TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    resolved_at TEXT,
    updated_at TEXT,
    FOREIGN KEY (shop_id) REFERENCES shops(id) ON DELETE RESTRICT
);
CREATE INDEX idx_events_shop ON events(shop_id);
CREATE INDEX idx_events_status ON events(status);
CREATE INDEX idx_events_datetime ON events(datetime DESC);
CREATE TABLE activity_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    action_type TEXT NOT NULL,
    event_id INTEGER,
    shop_name TEXT NOT NULL,
    shop_color TEXT NOT NULL,
    notes TEXT NOT NULL,
    timestamp TEXT NOT NULL,
    details TEXT
);
CREATE INDEX idx_history_timestamp ON activity_history(timestamp DESC);
CREATE INDEX idx_history_action ON activity_history(action_type);
PRAGMA user_version = 1;
"""

# New databases start with no shops, so the test data brings its own: plain names, then
# extras that poke at edge cases: Bangla name, very long name, punctuation, a shop with no
# entries at all.
SHOPS = [
    ("North Point", "#1D4ED8"),
    ("City Bazar", "#DC2626"),
    ("Corner Shop", "#C2410C"),
    ("Main Street", "#6D28D9"),
    ("Tech Land BD", "#047857"),
    ("Star Tech", "#0F766E"),
    ("ঢাকা কম্পিউটার", "#BE185D"),
    ("Mirpur Laptop House & Service Center (Branch 2)", "#4338CA"),
    ("Ryans", "#0369A1"),
    ("O'Neil's Repair", "#15803D"),
    ("Empty Shop", "#334155"),
]

NOTES = [
    "Laptop not charging, adapter checked",
    "Replace keyboard on HP 15s",
    "Customer wants SSD upgrade, 512GB",
    "Monitor flickering after 10 minutes",
    "Windows activation issue",
    "Printer paper jam, rollers worn",
    "RAM upgrade 8GB to 16GB",
    "Battery swelling — do not power on",
    "Screen replacement, Dell Inspiron 3511",
    "Wi-Fi card dropping connection",
    "Data recovery from failed HDD",
    "Fan noise, needs cleaning and thermal paste",
    "UPS beeping, battery replacement",
    "BIOS password reset requested",
    "Courier pickup at 4pm",
    "Invoice sent, waiting for payment",
    "Warranty claim submitted to distributor",
    "Call back customer: 01XXXXXXXXX",
    "ল্যাপটপ চার্জ হচ্ছে না",
    "কীবোর্ড পরিবর্তন করতে হবে",
    "Mixed text: SSD ইনস্টল done",
    "Emoji test 🔧💻✅",
    "Quotes \"inside\" and 'single' and <angle> & ampersand",
    "Very long note: " + "the customer described the problem in great detail and asked us to note every step. " * 6,
    "Line one\nLine two\nLine three",
    "x",
]

FOLLOW_UPS = [
    "Called customer, no answer",
    "Part ordered",
    "Part arrived",
    "Customer approved the quote",
    "Tested OK, ready for pickup",
    "Customer will come tomorrow",
    "আবার যোগাযোগ করা হয়েছে",
]


def ts(d: datetime) -> str:
    return d.strftime("%Y-%m-%dT%H:%M:%S.%f")


def build(out_dir: Path, count: int, seed: int) -> None:
    rng = random.Random(seed)
    now = datetime.now().replace(microsecond=rng.randint(0, 999999))
    out_dir.mkdir(parents=True, exist_ok=True)
    db = out_dir / "tracker.db"
    for suffix in ("", "-wal", "-shm"):
        p = out_dir / f"tracker.db{suffix}"
        if p.exists():
            p.unlink()

    conn = sqlite3.connect(db)
    conn.executescript(SCHEMA)
    created = ts(now - timedelta(days=200))
    for name, color in SHOPS:
        conn.execute("INSERT INTO shops (name, color, created_at) VALUES (?, ?, ?)", (name, color, created))
    shops = conn.execute("SELECT id, name, color FROM shops WHERE name != 'Empty Shop'").fetchall()
    weights = [30, 25, 18, 12, 6, 4, 2, 1, 1, 1][: len(shops)]

    def add(dt, shop, notes, status, resolved_at=None):
        cur = conn.execute(
            "INSERT INTO events (datetime, shop_id, notes, status, resolved_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            (ts(dt), shop[0], notes, status, ts(resolved_at) if resolved_at else None, ts(resolved_at or dt)),
        )
        return cur.lastrowid

    def history(action, ev_id, shop, notes, when, details):
        conn.execute(
            "INSERT INTO activity_history (action_type, event_id, shop_name, shop_color, notes, timestamp, details) VALUES (?, ?, ?, ?, ?, ?, ?)",
            (action, ev_id, shop[1], shop[2], notes, ts(when), details),
        )

    for _ in range(count):
        # Most entries are recent; a tail goes back ~6 months.
        age = timedelta(days=min(rng.expovariate(1 / 20), 180), hours=rng.randint(0, 23), minutes=rng.randint(0, 59))
        dt = now - age
        shop = rng.choices(shops, weights=weights)[0]
        entries = [{"text": rng.choice(NOTES), "time": ts(dt)}]
        t = dt
        for _ in range(rng.choices([0, 1, 2, 4], weights=[60, 25, 10, 5])[0]):
            t = min(t + timedelta(hours=rng.randint(1, 48)), now)
            entries.append({"text": rng.choice(FOLLOW_UPS), "time": ts(t)})
        notes = json.dumps(entries, ensure_ascii=False)
        resolved = age > timedelta(days=3) and rng.random() < 0.7
        resolved_at = min(t + timedelta(hours=rng.randint(1, 72)), now) if resolved else None
        ev = add(dt, shop, notes, "resolved" if resolved else "pending", resolved_at)
        history("created", ev, shop, notes, dt, "Created")
        if resolved:
            history("resolved", ev, shop, notes, resolved_at, "Marked resolved")

    # Hand-placed edge cases.
    s = {name: row for row in shops for name in [row[1]]}
    add(now - timedelta(minutes=2), s["North Point"], json.dumps([{"text": "Just added a moment ago", "time": ts(now - timedelta(minutes=2))}]), "pending")
    midnight = now.replace(hour=0, minute=0, second=0, microsecond=0)
    add(midnight, s["Corner Shop"], json.dumps([{"text": "Exactly midnight today", "time": ts(midnight)}]), "pending")
    add(midnight - timedelta(seconds=1), s["Corner Shop"], json.dumps([{"text": "One second before midnight (yesterday)", "time": ts(midnight - timedelta(seconds=1))}]), "pending")
    add(now + timedelta(days=2), s["Main Street"], json.dumps([{"text": "Future-dated entry (clock skew)", "time": ts(now + timedelta(days=2))}]), "pending")
    # Old Python app shapes: plain-text notes, a JSON array of strings, and the old in_progress status.
    add(now - timedelta(days=40), s["City Bazar"], "Legacy plain-text note from the Python app", "pending")
    add(now - timedelta(days=41), s["City Bazar"], json.dumps(["legacy string entry 1", "legacy string entry 2"]), "pending")
    add(now - timedelta(days=42), s["North Point"], "Legacy in_progress status (should show as pending)", "in_progress")
    add(now - timedelta(days=5), s["Star Tech"], "", "pending")  # empty notes
    # Two near-identical entries for the same shop, same minute.
    dup = now - timedelta(hours=5)
    for _ in range(2):
        add(dup, s["Tech Land BD"], json.dumps([{"text": "Possible duplicate entry", "time": ts(dup)}]), "pending")

    # History older than 60 days, which should be pruned when History opens.
    history("created", None, s["Ryans"], "Old history row (should be pruned)", now - timedelta(days=75), "Created")
    history("deleted", None, s["Ryans"], "Deleted entry from last week", now - timedelta(days=7), "Deleted (was pending)")

    conn.commit()
    total, pending = conn.execute("SELECT COUNT(*), SUM(status != 'resolved') FROM events").fetchone()
    conn.close()
    print(f"{db}: {len(SHOPS)} shops, {total} entries ({pending} pending)")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--stress", action="store_true", help="5000 entries for scrolling/perf testing")
    ap.add_argument("--seed", type=int, default=7)
    a = ap.parse_args()
    if a.stress:
        build(ROOT / "test-data-stress", 5000, a.seed)
    else:
        build(ROOT / "test-data", 300, a.seed)
