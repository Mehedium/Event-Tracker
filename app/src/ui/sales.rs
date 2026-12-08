//! Add sale: date, then sale, profit and cost, each typed by hand (none fills in from the
//! others). The margin and the cost/profit split roll to their new values. A save checks the
//! day first (warn, never block), then plays a short glow and spark, and offers Undo.

use chrono::{Datelike, NaiveDate};
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Ui};

use super::icons::Icon;
use super::portal_ui::PThen;
use super::theme::{self, font, num, size, t};
use super::widgets::{self as w, Btn, Input, Kind, TbBtn};
use super::App;
use crate::portal::{model, PCmd, PWrite, Sale};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Sale,
    Cost,
    Profit,
}

/// On-screen order.
const FIELDS: [Field; 3] = [Field::Sale, Field::Profit, Field::Cost];
const CELEBRATE: f64 = 0.8;

#[derive(Default)]
pub struct SaleUi {
    /// None = today.
    pub date: Option<NaiveDate>,
    vals: [String; 3],
    pub editing: Option<Sale>,
    pub saving: bool,
    pub focus: Option<Field>,
    invalid: [bool; 3],
    celebrate_at: Option<f64>,
    pub last_write: Option<PWrite>,
    focused_once: bool,
}

fn idx(f: Field) -> usize {
    match f {
        Field::Sale => 0,
        Field::Cost => 1,
        Field::Profit => 2,
    }
}

pub fn parse_amount(s: &str) -> Option<f64> {
    let c: String = s.chars().filter(|c| !matches!(c, ',' | ' ' | '\u{9f3}')).collect();
    if c.is_empty() {
        return None;
    }
    c.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn fmt_amount(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.2}").trim_end_matches('0').to_string()
    }
}

impl SaleUi {
    fn val(&self, f: Field) -> Option<f64> {
        parse_amount(&self.vals[idx(f)])
    }

    /// The user typed into `f`.
    pub fn edited(&mut self, f: Field) {
        self.invalid[idx(f)] = false;
    }

    pub fn clear(&mut self) {
        self.vals = Default::default();
        self.editing = None;
        self.invalid = [false; 3];
        self.focus = Some(Field::Sale);
    }

    pub fn start_edit(&mut self, s: &Sale) {
        self.clear();
        self.date = NaiveDate::parse_from_str(&s.date, "%Y-%m-%d").ok();
        self.vals = [fmt_amount(s.sale), fmt_amount(s.cost), fmt_amount(s.profit)];
        self.editing = Some(s.clone());
        self.focus = Some(Field::Sale);
    }

    pub fn celebrate(&mut self, ctx: &egui::Context) {
        if w::reduce_motion() {
            self.clear();
        } else {
            self.celebrate_at = Some(ctx.input(|i| i.time));
        }
    }

    pub fn day(&self) -> NaiveDate {
        self.date.unwrap_or_else(|| crate::portal::shop_now().date())
    }
}

impl App {
    pub(super) fn sales_page(&mut self, ui: &mut Ui, panel: Rect) {
        if self.portal_signed_out(ui, panel) {
            return;
        }
        let k = t();
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let today = crate::portal::shop_now().date();
        // Finish a celebration: the saved figures leave, the form is ready again.
        if let Some(t0) = self.sale.celebrate_at {
            if now - t0 >= CELEBRATE {
                self.sale.celebrate_at = None;
                self.sale.clear();
            } else {
                ctx.request_repaint();
            }
        }
        let celebrating = self.sale.celebrate_at.map(|t0| ((now - t0) / CELEBRATE) as f32);
        // Page entrance: the same arrival as the Price list's List | Grid switch (0.5 s, opacity
        // by smoothstep, a 10 px ease-out rise).
        let tt = if w::reduce_motion() { 1.0 } else { (((now - self.page_since) / 0.5) as f32).clamp(0.0, 1.0) };
        let (enter, rise) = (w::smoothstep(0.0, 0.85, tt), 1.0 - w::ease_out(tt));
        if tt < 1.0 {
            ctx.request_repaint();
        }

        // ── Control row: date stepper, refresh. ──
        let cy = panel.top() + 12.0 + 15.0;
        let day = self.sale.day();
        let prev = TbBtn::new(Icon::ChevronLeft).size(30.0, 30.0).show_at(ui, Rect::from_min_size(pos2(panel.left() + 12.0, cy - 15.0), vec2(30.0, 30.0)), Id::unique("sale-prev"));
        w::tip(&prev, "Previous day", None);
        let label = format!("{}, {} {} {}", day.format("%a"), day.day(), model::MONTHS[day.month0() as usize], day.year());
        let lg = w::text(ui, &label, num(size::BASE, 500), k.text_primary);
        let lr = Rect::from_min_size(pos2(panel.left() + 12.0 + 32.0, cy - 15.0), vec2(lg.size().x.max(132.0) + 16.0, 30.0));
        w::put_center(ui.painter(), &lg, lr.center(), k.text_primary);
        let next_r = Rect::from_min_size(pos2(lr.right() + 2.0, cy - 15.0), vec2(30.0, 30.0));
        let can_next = day < today;
        let next = TbBtn::new(Icon::ChevronRight).size(30.0, 30.0).show_faded(ui, next_r, Id::unique("sale-next"), if can_next { 1.0 } else { 0.35 });
        if can_next {
            w::tip(&next, "Next day", None);
        }
        if prev.clicked() {
            self.sale.date = day.pred_opt();
        }
        if next.clicked() && can_next {
            self.sale.date = day.succ_opt().filter(|d| *d < today);
        }
        if day != today {
            let b = Btn::new("Today").sm().kind(Kind::Ghost);
            let bw = b.measure(ui);
            if b.id("sale-today").show_at(ui, Rect::from_min_size(pos2(next_r.right() + 6.0, cy - 13.0), vec2(bw, 26.0))).clicked() {
                self.sale.date = None;
            }
        }
        self.refresh_btn(ui, Rect::from_min_size(pos2(panel.right() - 12.0 - 30.0, cy - 15.0), vec2(30.0, 30.0)));

        // ── Form: centred in the page (a little above the middle), Save across the full row. ──
        let colw = (panel.width() - 48.0).min(560.0);
        let left = panel.center().x - colw / 2.0;
        let missing = if self.pm.loaded && self.sale.editing.is_none() { self.pm.missing_days(today) } else { Vec::new() };
        let edit_h = if self.sale.editing.is_some() { 34.0 } else { 0.0 };
        let form_h = edit_h + 20.0 + 34.0 + 22.0 + 8.0 + 8.0 + 18.0 + 14.0 + 36.0 + if missing.is_empty() { 0.0 } else { 28.0 + 26.0 };
        let below_row = cy + 15.0 + 24.0;
        let room = panel.bottom() - below_row;
        let mut y = (below_row + ((room - form_h) * 0.42).max(0.0)).round() + 10.0 * rise;
        let mut p = ui.painter().clone();
        p.multiply_opacity(enter);

        if let Some(e) = self.sale.editing.clone() {
            let g = w::text(ui, &format!("Editing the {} entry", model::short_date(&e.date, today.year())), font(size::SM, 500), k.text_secondary);
            w::put_left(&p, &g, left, y + 13.0, k.text_secondary);
            let b = Btn::new("Cancel").sm().kind(Kind::Ghost);
            let bw = b.measure(ui);
            if b.id("sale-cancel-edit").show_at(ui, Rect::from_min_size(pos2(left + colw - bw, y), vec2(bw, 26.0))).clicked() {
                self.sale.clear();
            }
            y += edit_h;
        }

        let gap = 12.0;
        let fw = (colw - 2.0 * gap) / 3.0;
        let mut enter_pressed = false;
        let busy = self.sale.saving || celebrating.is_some();
        for (i, f) in FIELDS.into_iter().enumerate() {
            let x = left + i as f32 * (fw + gap);
            let label = match f {
                Field::Sale => "Sale",
                Field::Profit => "Profit",
                Field::Cost => "Cost",
            };
            let g = w::text(ui, label, font(size::SM, 500), k.text_secondary);
            p.galley(pos2(x, y), g, k.text_secondary);
            let r = Rect::from_min_size(pos2(x, y + 20.0), vec2(fw, 34.0));
            let id = Id::unique(("sale-field", idx(f)));
            if self.sale.focus == Some(f) || (!self.sale.focused_once && f == Field::Sale) {
                let mut flag = true;
                if w::take_focus(ui, &mut flag, id) {
                    self.sale.focus = None;
                    self.sale.focused_once = true;
                }
            }
            let o = Input::new(id, &mut self.sale.vals[idx(f)]).placeholder("0").invalid(self.sale.invalid[idx(f)]).show_at(ui, r);
            if o.changed && !busy {
                self.sale.edited(f);
            }
            enter_pressed |= o.enter;
        }
        y += 20.0 + 34.0 + 22.0;

        // Split bar + margin, both easing to their targets.
        let (sale, cost, profit) = (self.sale.val(Field::Sale), self.sale.val(Field::Cost), self.sale.val(Field::Profit));
        let s = sale.unwrap_or(0.0);
        let (cost_share, profit_share) = if s > 0.0 { ((cost.unwrap_or(0.0) / s).clamp(0.0, 1.0) as f32, (profit.unwrap_or(0.0) / s).clamp(0.0, 1.0) as f32) } else { (0.0, 0.0) };
        let margin = if s > 0.0 { (profit.unwrap_or(0.0) / s * 100.0) as f32 } else { 0.0 };
        let dur = if w::reduce_motion() { 0.0 } else { 0.35 };
        let c_anim = ctx.animate_value_with_time(Id::unique("sale-cost-share"), cost_share, dur);
        let p_anim = ctx.animate_value_with_time(Id::unique("sale-profit-share"), profit_share, dur);
        let m_anim = ctx.animate_value_with_time(Id::unique("sale-margin"), margin, dur);
        let bar = Rect::from_min_size(pos2(left, y), vec2(colw, 8.0));
        w::fill(&p, bar, 4.0, k.ink(0.06));
        if c_anim > 0.001 {
            w::fill(&p, Rect::from_min_size(bar.min, vec2(colw * c_anim, 8.0)), 4.0, k.ink(0.22));
        }
        if p_anim > 0.001 {
            let pr = Rect::from_min_max(pos2(bar.right() - colw * p_anim, bar.top()), bar.max);
            w::fill(&p, pr, 4.0, k.accent);
        }
        let ml = if s <= 0.0 {
            String::new()
        } else if margin < 0.0 {
            format!("{:.0}% loss", -m_anim)
        } else {
            format!("{:.0}% margin", m_anim)
        };
        let mc = if margin < 0.0 { k.danger } else { k.text_secondary };
        let mg = w::text(ui, &ml, num(size::SM, 500), mc);
        let mpos = pos2(left, bar.bottom() + 8.0);
        p.galley(mpos, mg.clone(), mc);

        // Save: the full width of the form.
        let label = if self.sale.editing.is_some() { "Update" } else { "Save" };
        let btn = Btn::new(label).icon(Icon::Check, 15.0).kind(Kind::Primary).enabled(!busy).width(colw);
        let br = Rect::from_min_size(pos2(left, bar.bottom() + 8.0 + 18.0 + 14.0), vec2(colw, 36.0));
        let resp = btn.id("sale-save").show_at(ui, br);
        w::tip(&resp, label, Some("Enter"));

        // The celebration: a soft glow on the figures and a light spark from the button.
        if let Some(tc) = celebrating {
            let fade = 1.0 - w::ease_out(tc.clamp(0.0, 1.0));
            let glow = k.accent_a(0.30 * fade);
            w::halo(&p, bar.expand(1.0), 5.0, 6.0 * fade, glow);
            let mr = Rect::from_min_size(mpos, mg.size()).expand2(vec2(6.0, 2.0));
            w::fill(&p, mr, 6.0, k.accent_a(0.10 * fade));
            let e = w::ease_out((tc / 0.75).clamp(0.0, 1.0));
            for i in 0..12 {
                let a = i as f32 / 12.0 * std::f32::consts::TAU + 0.26;
                let dist = 8.0 + 30.0 * e;
                let c = br.center() + vec2(a.cos(), a.sin()) * dist;
                let col = if i % 2 == 0 { k.accent } else { theme::lerp(k.accent, Color32::WHITE, 0.4) };
                p.circle_filled(c, 2.2 * (1.0 - e * 0.6), theme::fade(col, 1.0 - e));
            }
        }

        if (resp.clicked() || enter_pressed) && !busy {
            self.save_sale();
        }

        // Missing days (operating days in the last 30 with no sale), centred under the form.
        if !missing.is_empty() {
            let y = br.bottom() + 28.0;
            let g = w::text(ui, "No sale yet", font(size::SM, 400), k.text_tertiary);
            let mut chips: Vec<(chrono::NaiveDate, String, f32)> = Vec::new();
            let mut row_w = g.size().x;
            for d in missing.iter().rev().take(8) {
                let l = model::short_date(&model::iso(*d), today.year());
                let bw = Btn::new(&l).sm().measure(ui);
                if row_w + 10.0 + bw > colw - 40.0 {
                    break;
                }
                row_w += if chips.is_empty() { 10.0 } else { 6.0 } + bw;
                chips.push((*d, l, bw));
            }
            chips.reverse();
            let more = missing.len() - chips.len();
            let more_g = (more > 0).then(|| w::text(ui, &format!("+{more}"), num(size::SM, 400), k.text_tertiary));
            if let Some(mg) = &more_g {
                row_w += 8.0 + mg.size().x;
            }
            let mut x = (panel.center().x - row_w / 2.0).round();
            w::put_left(&p, &g, x, y + 13.0, k.text_tertiary);
            x += g.size().x + 10.0;
            for (d, l, bw) in &chips {
                let r = Rect::from_min_size(pos2(x, y), vec2(*bw, 26.0));
                if Btn::new(l).sm().id(("missing", model::iso(*d))).show_at(ui, r).clicked() {
                    self.sale.date = Some(*d);
                    self.sale.focus = Some(Field::Sale);
                }
                x += bw + 6.0;
            }
            if let Some(mg) = more_g {
                w::put_left(&p, &mg, x + 2.0, y + 13.0, k.text_tertiary);
            }
        }
        let _ = ui.allocate_rect(Rect::NOTHING, Sense::hover());
    }

    fn save_sale(&mut self) {
        let (sale, cost, profit) = (self.sale.val(Field::Sale), self.sale.val(Field::Cost), self.sale.val(Field::Profit));
        self.sale.invalid = [sale.is_none_or(|v| v <= 0.0), cost.is_none(), profit.is_none()];
        if self.sale.invalid.iter().any(|b| *b) {
            self.sale.focus = FIELDS.into_iter().find(|f| self.sale.invalid[idx(*f)]);
            return;
        }
        let date = model::iso(self.sale.day());
        self.sale.saving = true;
        if let Some(before) = self.sale.editing.clone() {
            let w = PWrite::UpdateSale { id: before.id.clone(), base: before.update_time.clone(), date, sale: sale.unwrap_or(0.0), cost: cost.unwrap_or(0.0), profit: profit.unwrap_or(0.0) };
            self.sale.last_write = Some(w.clone());
            self.pwrite(w, PThen::SaveSale { id: before.id.clone(), edit: Some(before) });
        } else {
            let tag = self.ptag(PThen::CheckDay);
            self.portal.send(PCmd::CheckDay { tag, date });
        }
    }

    /// The same-day check passed (or the user chose a separate entry).
    pub(super) fn send_new_sale(&mut self, date: String) {
        let (Some(sale), Some(cost), Some(profit)) = (self.sale.val(Field::Sale), self.sale.val(Field::Cost), self.sale.val(Field::Profit)) else {
            self.sale.saving = false;
            return;
        };
        self.sale.saving = true;
        let id = crate::portal::auto_id();
        let w = PWrite::CreateSale { id: id.clone(), date, sale, cost, profit };
        self.sale.last_write = Some(w.clone());
        self.pwrite(w, PThen::SaveSale { id, edit: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(ui: &mut SaleUi, f: Field, v: &str) {
        ui.vals[idx(f)] = v.into();
        ui.edited(f);
    }

    #[test]
    fn fields_never_fill_each_other() {
        let mut s = SaleUi::default();
        typed(&mut s, Field::Sale, "12,000");
        typed(&mut s, Field::Profit, "2000");
        assert_eq!(s.vals[idx(Field::Cost)], "");
        typed(&mut s, Field::Cost, "9000");
        assert_eq!(s.vals[idx(Field::Sale)], "12,000");
        assert_eq!(s.vals[idx(Field::Profit)], "2000");
    }

    #[test]
    fn amounts_parse_with_separators() {
        assert_eq!(parse_amount("1,234.5"), Some(1234.5));
        assert_eq!(parse_amount(" "), None);
        assert_eq!(parse_amount("abc"), None);
    }
}
