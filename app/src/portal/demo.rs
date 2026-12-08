//! Demo mode for trying the portal pages without a Firestore project: start the app with
//! `PMCET_DEMO=1`. The pages read and write `portal_demo.db` beside `tracker.db`, seeded once
//! with made-up sales, warranty items and prices. Nothing goes over the network.
//! Delete `portal_demo.db` to start again from fresh dummy data.

use chrono::{Duration, NaiveDateTime};
use serde_json::{json, Map, Value};

use super::cache::Cache;
use super::fs::Doc;
use super::{model, PRICES, PRODUCTS, SALES, SHOPS};

/// Whether this run is a demo (`PMCET_DEMO` set to anything but "" or "0").
pub fn on() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("PMCET_DEMO").is_ok_and(|v| !v.is_empty() && v != "0"))
}

/// A small deterministic generator (the same dummy data every time).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[(self.next() % v.len() as u64) as usize]
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn doc(id: String, fields: Value) -> Doc {
    Doc { id, fields: obj(fields), update_time: "2026-01-01T00:00:00.000000Z".into() }
}

const SHOP_NAMES: [&str; 14] = ["Liton", "RB", "Arif", "RV", "SM", "Mahabub", "CC", "SS", "Masud", "HF", "Nishad Co-Op", "Bkash", "A To Z", "4 Eyes"];

const ITEMS: [&str; 24] = [
    "A4Tech OP-720 mouse", "Logitech K120 keyboard", "Xiaomi 23.8\" monitor", "Kingston 8GB DDR4 RAM", "Samsung 980 500GB SSD", "WD Blue 1TB HDD",
    "TP-Link Archer C6 router", "Havit H2002d headphone", "Orico 2.5\" HDD case", "USB to HDMI adapter", "9V adapter", "VGA cable 1.5m",
    "Gigabyte H610M motherboard", "Corsair CV550 PSU", "Asus RT-AX53U router", "SanDisk 64GB pendrive", "Transcend 32GB card", "Baseus 65W charger",
    "Anker USB-C hub", "Apple 20W adapter", "HP 680 cartridge", "Canon LBP2900 drum", "Fantech gaming mouse", "Rapoo wireless combo",
];

const NOTES: [&str; 8] = ["", "", "", "Box missing", "Customer will collect Friday", "Tested OK", "Scratch on side", "Replace if dead on arrival"];

pub const BRANDS: [&str; 14] = ["Apple", "Samsung", "Xiaomi", "Dell", "HP", "Lenovo", "Asus", "Logitech", "A4Tech", "TP-Link", "SanDisk", "Kingston", "Gigabyte", "Corsair"];
pub const TYPES: [&str; 12] = ["Keyboard", "Mouse", "Monitor", "Headphone", "RAM", "SSD", "Hard Drive", "Motherboard", "Router", "Power Supply", "Cables & Adapters", "Accessories"];

/// Fills an empty demo cache with dummy data and marks it as synced.
pub fn seed(c: &mut Cache, now: NaiveDateTime) {
    if c.meta("anchor").is_some() {
        return;
    }
    let mut r = Rng(0x5eed_2026);

    let shops: Vec<Doc> = SHOP_NAMES.iter().enumerate().map(|(i, n)| doc(format!("demo-shop-{i}"), json!({ "name": n }))).collect();

    // Sales: most operating days of the last 70, Fridays off, a few days missing.
    let mut sales = Vec::new();
    for back in 1..70 {
        let d = (now - Duration::days(back)).date();
        if chrono::Datelike::weekday(&d) == chrono::Weekday::Fri || (back < 20 && r.chance(12)) {
            continue;
        }
        let sale = r.range(8, 90) * 500;
        let profit = (sale as f64 * r.range(6, 22) as f64 / 100.0).round();
        let cost = sale as f64 - profit;
        sales.push(doc(
            format!("demo-sale-{back}"),
            json!({ "date": model::iso(d), "sale": sale, "cost": cost, "profit": profit, "profitPct": profit / sale as f64, "enteredBy": "Demo" }),
        ));
    }

    // Warranty items: about 140, newest first by number.
    let mut products = Vec::new();
    for i in 0..140 {
        let n = model::PROD_NUM_START + i;
        let when = now - Duration::hours((140 - i) * 11 + r.range(0, 9));
        let (date_label, time_label) = model::date_time_labels(when);
        let status = match r.range(0, 9) {
            0..=4 => "unmarked",
            5..=7 => "sold",
            _ => "returned",
        };
        let sn = if r.chance(70) { format!("SN{}{:06}", (b'A' + (r.next() % 26) as u8) as char, r.range(0, 999_999)) } else { String::new() };
        products.push(doc(
            format!("demo-prod-{n}"),
            json!({
                "trackNum": n, "desc": r.pick(&ITEMS), "shop": r.pick(&SHOP_NAMES), "sn": sn, "note": r.pick(&NOTES),
                "status": status, "dateISO": when.format("%Y-%m-%d").to_string(), "dateLabel": date_label, "timeLabel": time_label,
                "enteredBy": "Demo", "soldAtMillis": Value::Null, "createdAtMillis": when.and_utc().timestamp_millis(),
            }),
        ));
    }

    // Price list: a few hundred products across the brands and types.
    let mut prices = Vec::new();
    let series = ["Pro", "Lite", "Plus", "Max", "Air", "X", "S", "Neo", "Edge", "Prime", "", "", ""];
    for i in 0..320 {
        // Some have no brand: the web's "Generic".
        let brand = if r.chance(8) { "" } else { *r.pick(&BRANDS) };
        let typ = *r.pick(&TYPES);
        let code: String = (0..2).map(|_| (b'A' + (r.next() % 26) as u8) as char).collect();
        let model_name = format!("{code}-{} {}", r.range(10, 990), r.pick(&series)).trim().to_string();
        let price = r.range(3, 900) * 50;
        let notes = if r.chance(20) { *r.pick(&["Stock low", "New arrival", "1 year warranty", "Price checked today"]) } else { "" };
        let at = (now - Duration::days(r.range(0, 120))).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
        prices.push(doc(format!("demo-price-{i}"), json!({ "brand": brand, "type": typ, "model": model_name, "price": price, "notes": notes, "createdAt": at, "updatedAt": at })));
    }

    c.replace_all(SHOPS, &shops);
    c.replace_all(SALES, &sales);
    c.replace_all(PRODUCTS, &products);
    c.replace_all(PRICES, &prices);
    c.set_meta("price_brands", &serde_json::to_string(&BRANDS).unwrap_or_default());
    c.set_meta("price_types", &serde_json::to_string(&TYPES).unwrap_or_default());
    c.set_meta("off_days", "[]");
    c.set_meta("anchor", "demo");
    c.set_meta("last_full", &super::now_millis().to_string());
    c.set_meta("synced_at", &super::now_millis().to_string());
}
