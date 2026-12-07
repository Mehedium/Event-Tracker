//! Dates are stored as local time without a zone ("2026-10-18T14:23:43.175709").
//! Same output as the React build's `format.ts`.

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Timelike};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const BANGLA_DAYS: [&str; 7] = ["রবিবার", "সোমবার", "মঙ্গলবার", "বুধবার", "বৃহস্পতিবার", "শুক্রবার", "শনিবার"];

pub fn parse(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Some(d);
        }
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0))
}

pub fn bangla_day(s: &str) -> &'static str {
    parse(s).map(|d| BANGLA_DAYS[d.weekday().num_days_from_sunday() as usize]).unwrap_or("")
}

fn time12_of(d: &NaiveDateTime) -> String {
    let h = d.hour() % 12;
    let h = if h == 0 { 12 } else { h };
    format!("{h:02}:{:02} {}", d.minute(), if d.hour() >= 12 { "PM" } else { "AM" })
}

pub fn time12(s: &str) -> String {
    parse(s).map(|d| time12_of(&d)).unwrap_or_default()
}

fn date_short_of(d: &NaiveDateTime) -> String {
    format!("{:02} {} {:02}", d.day(), MONTHS[d.month0() as usize], d.year().rem_euclid(100))
}

pub fn date_short(s: &str) -> String {
    parse(s).map(|d| date_short_of(&d)).unwrap_or_else(|| s.to_string())
}

/// "17 Oct 26, 04:44 PM"
pub fn date_time(s: &str) -> String {
    format!("{}, {}", date_short(s), time12(s))
}

/// "Today, 04:44 PM" / "Yesterday, …" / "17 Oct 26, …"
pub fn relative_date_time(s: &str) -> String {
    let Some(d) = parse(s) else { return s.to_string() };
    let today = Local::now().date_naive();
    let diff = (today - d.date()).num_days();
    let label = match diff {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => date_short_of(&d),
    };
    format!("{label}, {}", time12_of(&d))
}

pub fn megabytes(n: u64) -> String {
    format!("{:.1}", n as f64 / 1_048_576.0)
}

/// What `white-space: normal` shows on one line: runs of spaces/newlines become one space.
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_the_web_build() {
        let s = "2026-10-18T14:23:43.175709";
        assert_eq!(date_short(s), "18 Oct 26");
        assert_eq!(time12(s), "02:23 PM");
        assert_eq!(date_time(s), "18 Oct 26, 02:23 PM");
        assert_eq!(bangla_day(s), "রবিবার");
        assert_eq!(time12("2026-10-18T00:05:00"), "12:05 AM");
        assert_eq!(time12("2026-10-18T12:00:00"), "12:00 PM");
        assert_eq!(date_short("garbage"), "garbage");
        assert_eq!(time12("garbage"), "");
        assert_eq!(bangla_day("garbage"), "");
        assert_eq!(megabytes(5 * 1_048_576 + 524_288), "5.5");
        assert_eq!(plural(1, "entry", "entries"), "1 entry");
        assert_eq!(plural(3, "entry", "entries"), "3 entries");
    }
}
