//! Date and time picking: a field that looks like an input and opens a popover, a month
//! calendar, and hour / minute / AM-PM columns. Clicks apply at once; the popover closes on a
//! date pick, an outside press or Esc.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Timelike};
use egui::{pos2, vec2, Id, Rect, Response, Sense, Ui};

use super::icons::Icon;
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Btn, Kind, TbBtn};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// An input-styled button showing `text` after `icon`.
pub fn field(ui: &mut Ui, id: Id, rect: Rect, icon: Icon, text: &str, open: bool) -> Response {
    let k = t();
    let resp = ui.interact(rect, id, Sense::click());
    let f = w::anim(ui, id.with("f"), open, w::T_FAST);
    w::input_box(ui.painter(), rect, f, false);
    w::icon(ui.painter(), pos2(rect.left() + 10.0 + 7.0, rect.center().y), 14.0, icon, k.text_tertiary);
    let g = w::trunc(ui, text, num(size::BASE, 400), k.text_primary, rect.width() - 40.0);
    w::put_left(ui.painter(), &g, rect.left() + 10.0 + 14.0 + 8.0, rect.center().y, k.text_primary);
    w::focus_ring(ui.painter(), &resp, rect, 8.0);
    resp
}

pub fn date_label(d: NaiveDate) -> String {
    format!("{}, {} {} {}", d.format("%a"), d.day(), &MONTHS[d.month0() as usize][..3], d.year())
}

pub fn time_label(t: NaiveTime) -> String {
    t.format("%-I:%M %p").to_string()
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let m = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(m.div_euclid(12), m.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

/// The calendar's body (popover width 7 × 34 + 10). `month`: the first of the shown month.
/// Returns a picked day.
pub fn calendar(ui: &mut Ui, id: Id, month: &mut NaiveDate, selected: NaiveDate, today: NaiveDate) -> Option<NaiveDate> {
    let k = t();
    let cell = vec2(34.0, 30.0);
    let width = cell.x * 7.0;
    let mut picked = None;

    // Header: ‹ December 2026 ›
    let (hr, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let prev = TbBtn::new(Icon::ChevronLeft).size(30.0, 30.0).icon_size(15.0).show_at(ui, Rect::from_min_size(pos2(hr.left(), hr.top() + 2.0), vec2(30.0, 30.0)), id.with("prev"));
    let next = TbBtn::new(Icon::ChevronRight).size(30.0, 30.0).icon_size(15.0).show_at(ui, Rect::from_min_size(pos2(hr.right() - 30.0, hr.top() + 2.0), vec2(30.0, 30.0)), id.with("next"));
    w::tip(&prev, "Previous month", None);
    w::tip(&next, "Next month", None);
    if prev.clicked() {
        *month = add_months(*month, -1);
    }
    if next.clicked() {
        *month = add_months(*month, 1);
    }
    let title = format!("{} {}", MONTHS[month.month0() as usize], month.year());
    let g = w::text(ui, &title, font(size::BASE, 600), k.text_primary);
    w::put_center(ui.painter(), &g, hr.center(), k.text_primary);

    // Weekday initials, Saturday first (the shop's week).
    let (wr, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    for (i, d) in ["Sa", "Su", "Mo", "Tu", "We", "Th", "Fr"].iter().enumerate() {
        let g = w::text(ui, d, font(size::XS, 500), k.text_tertiary);
        w::put_center(ui.painter(), &g, pos2(wr.left() + cell.x * (i as f32 + 0.5), wr.center().y), k.text_tertiary);
    }

    // Six weeks of days.
    let first = *month;
    let offset = (first.weekday().num_days_from_monday() + 2) % 7; // Sat = 0
    let start = first - Duration::days(offset as i64);
    let (gr, _) = ui.allocate_exact_size(vec2(width, cell.y * 6.0), Sense::hover());
    for i in 0..42 {
        let d = start + Duration::days(i);
        let r = Rect::from_min_size(pos2(gr.left() + cell.x * (i % 7) as f32, gr.top() + cell.y * (i / 7) as f32), cell).shrink(2.0);
        let resp = ui.interact(r, id.with(("day", i)), Sense::click());
        let h = w::anim(ui, resp.id.with("h"), resp.hovered(), w::T_FAST);
        let p = ui.painter();
        let sel = d == selected;
        let in_month = d.month() == first.month();
        if sel {
            w::fill(p, r, 7.0, k.accent_solid);
        } else if h > 0.0 {
            w::fill(p, r, 7.0, super::theme::fade(k.state_hover, h * 2.0));
        }
        if d == today && !sel {
            w::ring(p, r, 7.0, 1.0, k.accent_a(0.6));
        }
        let c = if sel {
            k.accent_contrast
        } else if in_month {
            k.text_primary
        } else {
            k.text_tertiary
        };
        let g = w::text(ui, &d.day().to_string(), num(size::SM, if sel { 600 } else { 400 }), c);
        w::put_center(p, &g, r.center(), c);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sel, date_label(d)));
        if resp.clicked() {
            picked = Some(d);
        }
    }

    // Today.
    let (fr, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let b = Btn::new("Today").sm().kind(Kind::Ghost);
    let bw = b.measure(ui);
    if b.id(id.with("today")).show_at(ui, Rect::from_min_size(pos2(fr.center().x - bw / 2.0, fr.top() + 4.0), vec2(bw, 26.0))).clicked() {
        *month = first_of(today);
        picked = Some(today);
    }
    picked
}

/// Hour (1–12), minute (00–59) and AM/PM columns. Returns the new time on a click.
pub fn clock(ui: &mut Ui, id: Id, cur: NaiveTime, scroll_on_open: bool) -> Option<NaiveTime> {
    let k = t();
    let row_h = 28.0;
    let col_w = 56.0;
    let rows_shown = 7.0;
    let (h12, pm) = {
        let (pm, h) = cur.hour12();
        (h, pm)
    };
    let minute = cur.minute();
    let mut out = None;
    let set = |h12: u32, m: u32, pm: bool| {
        let h24 = (h12 % 12) + if pm { 12 } else { 0 };
        NaiveTime::from_hms_opt(h24, m, 0)
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
        // A scrolling column of options.
        let column = |ui: &mut Ui, salt: &str, items: &[(String, bool)]| -> Option<usize> {
            let mut hit = None;
            // A top-down box of its own: the row around it lays out left to right.
            ui.allocate_ui_with_layout(vec2(col_w, row_h * rows_shown), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().id_salt(id.with(salt)).max_height(row_h * rows_shown).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for (i, (label, sel)) in items.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(col_w, row_h), Sense::click());
                    let r = r.shrink2(vec2(3.0, 2.0));
                    let h = w::anim(ui, resp.id.with("h"), resp.hovered(), w::T_FAST);
                    if *sel {
                        w::fill(ui.painter(), r, 7.0, k.accent_solid);
                        if scroll_on_open {
                            ui.scroll_to_rect(r, Some(egui::Align::Center));
                        }
                    } else if h > 0.0 {
                        w::fill(ui.painter(), r, 7.0, super::theme::fade(k.state_hover, h * 2.0));
                    }
                    let c = if *sel { k.accent_contrast } else { k.text_primary };
                    let g = w::text(ui, label, num(size::BASE, if *sel { 600 } else { 400 }), c);
                    w::put_center(ui.painter(), &g, r.center(), c);
                    if resp.clicked() {
                        hit = Some(i);
                    }
                }
            });
            });
            hit
        };
        let hours: Vec<(String, bool)> = (1..=12).map(|h| (h.to_string(), h == h12)).collect();
        if let Some(i) = column(ui, "h", &hours) {
            out = set(i as u32 + 1, minute, pm);
        }
        let mins: Vec<(String, bool)> = (0..60).map(|m| (format!("{m:02}"), m == minute)).collect();
        if let Some(i) = column(ui, "m", &mins) {
            out = set(h12, i as u32, pm);
        }
        let ampm: Vec<(String, bool)> = vec![("AM".into(), !pm), ("PM".into(), pm)];
        if let Some(i) = column(ui, "ap", &ampm) {
            out = set(h12, minute, i == 1);
        }
    });
    let width = col_w * 3.0 + 8.0;
    let (fr, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let b = Btn::new("Now").sm().kind(Kind::Ghost);
    let bw = b.measure(ui);
    if b.id(id.with("now")).show_at(ui, Rect::from_min_size(pos2(fr.center().x - bw / 2.0, fr.top() + 6.0), vec2(bw, 26.0))).clicked() {
        let n = crate::portal::shop_now().time();
        out = NaiveTime::from_hms_opt(n.hour(), n.minute(), 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_wrap_across_years() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(add_months(d, 1), NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
        assert_eq!(add_months(d, -12), NaiveDate::from_ymd_opt(2025, 12, 1).unwrap());
    }

    #[test]
    fn labels() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        assert_eq!(date_label(d), "Tue, 8 Dec 2026");
        assert_eq!(time_label(NaiveTime::from_hms_opt(15, 5, 0).unwrap()), "3:05 PM");
    }
}
