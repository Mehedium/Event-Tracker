//! Typed views of the cached documents, plus the web portal's helper rules ported 1:1:
//! the shop alias map, the next product number, missing sales days and date labels.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde_json::{Map, Value};

use super::auth::Account;
use super::fs::Doc;

#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    pub id: String,
    pub date: String,
    pub sale: f64,
    pub cost: f64,
    pub profit: f64,
    pub entered_by: String,
    pub update_time: String,
    /// Saved here but not sent yet (offline).
    pub pending: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Product {
    pub id: String,
    pub track_num: i64,
    pub desc: String,
    pub shop: String,
    pub sn: String,
    pub note: String,
    /// sold | returned | unmarked
    pub status: String,
    pub date_iso: String,
    pub date_label: String,
    pub time_label: String,
    pub entered_by: String,
    pub update_time: String,
    pub pending: bool,
    /// Lower-cased text the search box matches against.
    pub hay: String,
}

fn num(m: &Map<String, Value>, k: &str) -> f64 {
    match m.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn s(m: &Map<String, Value>, k: &str) -> String {
    match m.get(k) {
        Some(Value::String(v)) => v.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// One `price_list` row: whole Tk, brand and type from the shared lists.
#[derive(Clone, Debug, PartialEq)]
pub struct PriceItem {
    pub id: String,
    pub brand: String,
    pub typ: String,
    pub model: String,
    pub price: i64,
    pub notes: String,
    pub created_at: String,
    /// ISO time the web or this app last changed it ("" when unknown).
    pub updated_at: String,
    pub update_time: String,
    pub pending: bool,
    /// Lower-cased text the search box matches against.
    pub hay: String,
}

impl PriceItem {
    pub fn from_doc(d: &Doc, pending: bool) -> PriceItem {
        let f = &d.fields;
        let (brand, typ, model, notes) = (s(f, "brand").trim().to_string(), s(f, "type").trim().to_string(), s(f, "model").trim().to_string(), s(f, "notes").trim().to_string());
        let brand = if brand.is_empty() { GENERIC.to_string() } else { brand };
        let price = num(f, "price").round() as i64;
        let hay = format!("{brand} {typ} {model} {notes} {price}").to_lowercase();
        PriceItem { id: d.id.clone(), brand, typ, model, price, notes, created_at: s(f, "createdAt"), updated_at: s(f, "updatedAt"), update_time: d.update_time.clone(), pending, hay }
    }

    /// Milliseconds of `updated_at`, for "3 days ago".
    pub fn updated_millis(&self) -> Option<i64> {
        chrono::DateTime::parse_from_rfc3339(&self.updated_at).ok().map(|d| d.timestamp_millis())
    }
}

/// A price with no brand: the web shows `it.brand || "Generic"`. The app treats it as a brand
/// called Generic everywhere, and stores it as "" like the web.
pub const GENERIC: &str = "Generic";

/// The brand as stored in Firestore: Generic is "".
pub fn stored_brand(brand: &str) -> &str {
    let b = brand.trim();
    if b.eq_ignore_ascii_case(GENERIC) {
        ""
    } else {
        b
    }
}

/// The web portal's lists when `settings/price_list_brands` / `_types` don't exist yet.
pub const DEFAULT_BRANDS: [&str; 24] = [
    "Apple", "Samsung", "Xiaomi", "Realme", "Vivo", "Oppo", "OnePlus", "Google Pixel", "Dell", "HP", "Lenovo", "Asus", "Acer", "Anker", "Baseus", "Havit", "A4Tech", "Logitech", "TP-Link",
    "SanDisk", "Transcend", "Gigabyte", "MSI", "Corsair",
];
pub const DEFAULT_TYPES: [&str; 19] = [
    "Keyboard", "Mouse", "Monitor", "Headphone", "Speaker", "RAM", "SSD", "Hard Drive", "Motherboard", "Processor", "Graphics Card", "Power Supply", "Casing", "UPS", "Router", "Printer", "Webcam",
    "Cables & Adapters", "Accessories",
];

impl Sale {
    pub fn from_doc(d: &Doc, pending: bool) -> Sale {
        let f = &d.fields;
        Sale {
            id: d.id.clone(),
            date: s(f, "date"),
            sale: num(f, "sale"),
            cost: num(f, "cost"),
            profit: num(f, "profit"),
            entered_by: s(f, "enteredBy"),
            update_time: d.update_time.clone(),
            pending,
        }
    }
}

impl Product {
    pub fn from_doc(d: &Doc, pending: bool) -> Product {
        let f = &d.fields;
        let track_num = num(f, "trackNum") as i64;
        let status = match s(f, "status").as_str() {
            "sold" => "sold",
            "returned" => "returned",
            _ => "unmarked",
        }
        .to_string();
        let mut date_iso = s(f, "dateISO");
        if date_iso.is_empty() {
            date_iso = parse_date_label(&s(f, "dateLabel")).unwrap_or_default();
        }
        let (desc, shop, sn, note) = (s(f, "desc"), s(f, "shop"), s(f, "sn"), s(f, "note"));
        let hay = format!("{track_num} {desc} {shop} {} {sn} {note}", canonical_shop(&shop)).to_lowercase();
        Product {
            id: d.id.clone(),
            track_num,
            desc,
            shop,
            sn,
            note,
            status,
            date_label: s(f, "dateLabel"),
            time_label: s(f, "timeLabel"),
            date_iso,
            entered_by: s(f, "enteredBy"),
            update_time: d.update_time.clone(),
            pending,
            hay,
        }
    }

    /// "07 Dec 26" from dateISO, else the stored label.
    pub fn date_display(&self) -> String {
        NaiveDate::parse_from_str(&self.date_iso, "%Y-%m-%d").map(|d| format!("{:02} {} {:02}", d.day(), MONTHS[d.month0() as usize], d.year() % 100)).unwrap_or_else(|_| self.date_label.clone())
    }
}

/// Everything the portal pages draw. Sent whole from the portal thread, like `worker::Model`.
#[derive(Default)]
pub struct PortalModel {
    /// Newest date first.
    pub sales: Vec<Sale>,
    /// Highest number first.
    pub products: Vec<Product>,
    /// Shop names for pickers: the portal's top shops, then the `shops` collection.
    pub shops: Vec<String>,
    pub off_days: HashSet<String>,
    pub account: Option<Account>,
    /// The cache holds a full copy (the skeleton shows until then).
    pub loaded: bool,
    pub syncing: bool,
    pub synced_at: Option<i64>,
    pub error: Option<String>,
    pub queued: usize,
    pub signing_in: bool,
    /// Brand, then model, case ignored.
    pub prices: Vec<PriceItem>,
    pub price_brands: Vec<String>,
    pub price_types: Vec<String>,
}

impl PortalModel {
    pub fn sales_on(&self, date: &str) -> Vec<&Sale> {
        self.sales.iter().filter(|s| s.date == date).collect()
    }

    pub fn next_track_num(&self) -> i64 {
        next_track_num(self.products.iter().map(|p| p.track_num))
    }

    /// Operating days in the last 30 without a sale (not Thursdays, not off days), oldest first.
    pub fn missing_days(&self, today: NaiveDate) -> Vec<NaiveDate> {
        let have: HashSet<&str> = self.sales.iter().map(|s| s.date.as_str()).collect();
        let mut v: Vec<NaiveDate> = (1..=30)
            .filter_map(|i| today.checked_sub_days(chrono::Days::new(i)))
            .filter(|d| d.weekday() != chrono::Weekday::Thu)
            .filter(|d| {
                let iso = iso(*d);
                !self.off_days.contains(&iso) && !have.contains(iso.as_str())
            })
            .collect();
        v.reverse();
        v
    }
}

pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const PROD_NUM_START: i64 = 2001;
pub const TOP_SHOPS: [&str; 10] = ["Liton", "RB", "Arif", "RV", "SM", "Mahabub", "CC", "SS", "Masud", "HF"];

pub fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// "7 Dec" (this year) or "7 Dec 2025".
pub fn short_date(iso_s: &str, this_year: i32) -> String {
    match NaiveDate::parse_from_str(iso_s, "%Y-%m-%d") {
        Ok(d) if d.year() == this_year => format!("{} {}", d.day(), MONTHS[d.month0() as usize]),
        Ok(d) => format!("{} {} {}", d.day(), MONTHS[d.month0() as usize], d.year()),
        Err(_) => iso_s.to_string(),
    }
}

/// `getNextAvailableProductNumber`: the lowest unused number from 2001.
pub fn next_track_num(used: impl Iterator<Item = i64>) -> i64 {
    let used: HashSet<i64> = used.collect();
    let mut n = PROD_NUM_START;
    while used.contains(&n) {
        n += 1;
    }
    n
}

/// The web tracker's default order ("newest first" in `TrackerView.jsx`): date descending, then
/// the time label descending compared as text with `localeCompare`, so the rows line up with
/// the web one for one. Equal rows keep Firestore's order (document id).
pub fn sort_products(products: &mut [Product]) {
    products.sort_by(|a, b| locale_cmp(&b.date_iso, &a.date_iso).then_with(|| locale_cmp(&b.time_label, &a.time_label)).then_with(|| a.id.cmp(&b.id)));
}

/// `String.prototype.localeCompare` for the characters dates and times use: spaces, then
/// punctuation, then digits, then letters (case only breaks ties). Plain byte order would put
/// ':' after the digits and "1:41 PM" above "12:00 PM", unlike the browser.
pub fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn rank(c: char) -> (u32, u32) {
        if c.is_whitespace() {
            (0, 0)
        } else if c.is_ascii_digit() {
            (2, c as u32)
        } else if c.is_alphabetic() {
            (3, c.to_lowercase().next().unwrap_or(c) as u32)
        } else {
            (1, c as u32)
        }
    }
    let primary = a.chars().map(rank).cmp(b.chars().map(rank));
    // Lower case before upper case, as ICU does, only when nothing else differs.
    primary.then_with(|| a.chars().map(|c| !c.is_lowercase()).cmp(b.chars().map(|c| !c.is_lowercase())))
}

/// `formatDateTimeLabels`: ("07 Dec 26", "3:05 PM").
pub fn date_time_labels(dt: NaiveDateTime) -> (String, String) {
    let date = format!("{:02} {} {:02}", dt.day(), MONTHS[dt.month0() as usize], dt.year() % 100);
    let h = dt.hour() % 12;
    let time = format!("{}:{:02} {}", if h == 0 { 12 } else { h }, dt.minute(), if dt.hour() >= 12 { "PM" } else { "AM" });
    (date, time)
}

/// `parseDateLabelToISO`: "7-12-26", "07 Dec 26", "07-Dec-2026".
pub fn parse_date_label(label: &str) -> Option<String> {
    let t = label.trim();
    let parts: Vec<&str> = t.split(['-', ' ']).filter(|p| !p.is_empty()).collect();
    if parts.len() != 3 {
        return None;
    }
    let day: u32 = parts[0].parse().ok()?;
    let mut year: i32 = parts[2].parse().ok()?;
    if year < 100 {
        year += 2000;
    }
    let month: u32 = match parts[1].parse::<u32>() {
        Ok(m) => m,
        Err(_) => MONTHS.iter().position(|m| m.eq_ignore_ascii_case(parts[1]))? as u32 + 1,
    };
    NaiveDate::from_ymd_opt(year, month, day).map(iso)
}

/// `SHOP_CANONICAL_MAP` from the web portal's productHelpers.js.
const ALIASES: &[(&str, &str)] = &[
    ("liton", "Liton"),
    ("liron", "Liton"),
    ("linon", "Liton"),
    ("lit", "Liton"),
    ("liton 23.04.22", "Liton"),
    ("pm to liron", "Liton"),
    ("rb", "RB"),
    ("arif", "Arif"),
    ("\"arif c c camera", "Arif"),
    ("arif c c camera", "Arif"),
    ("rv", "RV"),
    ("sm", "SM"),
    ("mahabub", "Mahabub"),
    ("mahbub", "Mahabub"),
    ("mhbub", "Mahabub"),
    ("cc", "CC"),
    ("c c", "CC"),
    ("ss", "SS"),
    ("ss t", "SS"),
    ("masud", "Masud"),
    ("madus", "Masud"),
    ("hf", "HF"),
    ("a to z", "A to Z"),
    ("connect", "Connect"),
    ("cnnect", "Connect"),
    ("jenat", "Jannat"),
    ("jennat", "Jannat"),
    ("suvo", "Suvo"),
    ("suvho", "Suvo"),
    ("4ey", "4EY"),
    ("4eys", "4EY"),
    ("ayan food", "Ayan Food"),
    ("ayan fod", "Ayan Food"),
    ("zim", "Zim"),
    ("monir", "Monir"),
    ("rasel", "Rasel"),
    ("rasel con", "Rasel"),
    ("rasel vai", "Rasel"),
];

pub fn canonical_shop(name: &str) -> String {
    let clean = name.trim().to_lowercase();
    ALIASES.iter().find(|(k, _)| *k == clean).map(|(_, v)| v.to_string()).unwrap_or_else(|| name.trim().to_string())
}

/// `shopMatchesFilter`.
pub fn shop_matches(record: &str, filter: &str) -> bool {
    let (r, f) = (record.trim(), filter.trim());
    if r.eq_ignore_ascii_case(f) {
        return true;
    }
    let (cr, cf) = (canonical_shop(r), canonical_shop(f));
    cr.eq_ignore_ascii_case(&cf) || cr.eq_ignore_ascii_case(f) || r.eq_ignore_ascii_case(&cf)
}

/// `getUnifiedShopList`: top shops, then the rest (case-insensitive unique).
pub fn unified_shops(extra: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = TOP_SHOPS.iter().map(|s| s.to_string()).collect();
    for name in extra {
        let n = name.trim().to_string();
        if !n.is_empty() && !v.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
            v.push(n);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_number_fills_the_first_gap_like_the_portal() {
        assert_eq!(next_track_num([].into_iter()), 2001);
        assert_eq!(next_track_num([2001, 2002, 2004].into_iter()), 2003);
    }

    #[test]
    fn products_sort_like_the_web_tracker() {
        let p = |id: &str, n: i64, date: &str, time: &str| Product {
            id: id.into(),
            track_num: n,
            desc: String::new(),
            shop: String::new(),
            sn: String::new(),
            note: String::new(),
            status: String::new(),
            date_iso: date.into(),
            date_label: String::new(),
            time_label: time.into(),
            entered_by: String::new(),
            update_time: String::new(),
            pending: false,
            hay: String::new(),
        };
        // #2810 refilled an old gap but is the newest entry: it leads, as on the web.
        let mut v = vec![
            p("a", 2811, "2026-09-13", "7:00 PM"),
            p("b", 2821, "2026-12-05", "2:57 PM"),
            p("c", 2810, "2026-12-05", "6:35 PM"),
            p("d", 2820, "2026-12-01", "5:33 PM"),
            p("e", 2830, "2026-12-01", "12:00 PM"),
            p("f", 2831, "2026-12-01", "1:41 PM"),
        ];
        sort_products(&mut v);
        let order: Vec<i64> = v.iter().map(|p| p.track_num).collect();
        // Same-day times compare as text the way localeCompare does: "5:33" > "12:00" > "1:41".
        assert_eq!(order, [2810, 2821, 2820, 2830, 2831, 2811]);
    }

    #[test]
    fn shop_aliases_match() {
        assert_eq!(canonical_shop(" Liron "), "Liton");
        assert!(shop_matches("mahbub", "Mahabub"));
        assert!(shop_matches("C C", "cc"));
        assert!(!shop_matches("RB", "RV"));
        assert_eq!(canonical_shop("New Shop"), "New Shop");
    }

    #[test]
    fn labels_match_the_portal() {
        let dt = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap().and_hms_opt(15, 5, 0).unwrap();
        assert_eq!(date_time_labels(dt), ("07 Dec 26".into(), "3:05 PM".into()));
        let dt = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap().and_hms_opt(0, 9, 0).unwrap();
        assert_eq!(date_time_labels(dt).1, "12:09 AM");
        assert_eq!(parse_date_label("7-12-26").as_deref(), Some("2026-12-07"));
        assert_eq!(parse_date_label("07 Dec 26").as_deref(), Some("2026-12-07"));
        assert_eq!(parse_date_label("junk"), None);
    }

    #[test]
    fn missing_days_skip_thursdays_and_off_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(); // Monday
        let mut m = PortalModel::default();
        for i in 1..=30 {
            let d = today - chrono::Days::new(i);
            if i != 2 && i != 3 {
                m.sales.push(Sale { id: i.to_string(), date: iso(d), sale: 1.0, cost: 0.0, profit: 1.0, entered_by: String::new(), update_time: String::new(), pending: false });
            }
        }
        // 5 Dec (Sat) and 4 Dec (Fri) have no sale; 4 Dec is an off day.
        m.off_days.insert("2026-12-04".into());
        assert_eq!(m.missing_days(today), vec![NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()]);
    }
}
