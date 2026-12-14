//! Screenshot runs for checking the UI without anyone at the screen (a development aid).
//!
//! `PMCET_SHOTS=<folder>` and `PMCET_SHOT_PLAN="name|action,action;name2|…"` make the app
//! set up each named state in turn, wait for its animations, save `<folder>/<name>.png` and
//! quit after the last one. Actions:
//! `theme=dark|light`, `size=WxH`, `page=events|sales|warranty|prices`,
//! `dialog=new|shops|history|settings`, `entry` (open the first row), `ask=move|delete`,
//! `menu=shop|sort`, `filter=<shop name>`, `product=new|edit`, `picker=date|time`,
//! `toasts` (one of each kind), `wait=<seconds>`, `fab` (press the page's floating button),
//! `scroll=<px>` (scroll the Price list), `hide=sales+warranty` (the page tabs hidden; empty
//! shows them all).

use std::io::Write;
use std::path::PathBuf;

use egui::{Context, ViewportCommand};

use super::{App, DialogKind, Menu, Page};

/// A screenshot run is going (its window may not have focus; popovers stay open).
pub fn active() -> bool {
    std::env::var_os("PMCET_SHOTS").is_some()
}

struct Shot {
    name: String,
    actions: Vec<(String, String)>,
}

pub struct Runner {
    dir: PathBuf,
    plan: Vec<Shot>,
    /// Index of the shot being set up, and when its actions ran.
    at: usize,
    started: Option<f64>,
    asked: bool,
    wait: f64,
    /// Filled by the screenshot callback.
    slot: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

impl Runner {
    pub fn from_env() -> Option<Runner> {
        let dir = PathBuf::from(std::env::var_os("PMCET_SHOTS")?);
        let plan = std::env::var("PMCET_SHOT_PLAN").ok()?;
        let plan = plan
            .split(';')
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                let (name, acts) = s.split_once('|').unwrap_or((s, ""));
                let actions = acts
                    .split(',')
                    .filter(|a| !a.trim().is_empty())
                    .map(|a| {
                        let (k, v) = a.split_once('=').unwrap_or((a, ""));
                        (k.trim().to_string(), v.trim().to_string())
                    })
                    .collect();
                Shot { name: name.trim().to_string(), actions }
            })
            .collect();
        let _ = std::fs::create_dir_all(&dir);
        Some(Runner { dir, plan, at: 0, started: None, asked: false, wait: 1.3, slot: Default::default() })
    }

    pub fn tick(&mut self, app: &mut App, ctx: &Context) {
        ctx.request_repaint();
        let now = ctx.input(|i| i.time);
        // Save a screenshot that arrived.
        let shot = self.slot.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = shot {
            if let Some(s) = self.plan.get(self.at) {
                let path = self.dir.join(format!("{}.png", s.name));
                let _ = save_png(&path, &img);
            }
            self.at += 1;
            self.started = None;
            self.asked = false;
        }
        if self.at >= self.plan.len() {
            if now - app.started > 2.0 {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if !app.ready || now - app.started < 1.5 {
            return;
        }
        match self.started {
            None => {
                self.wait = 1.3;
                // Each shot starts from a clean page.
                app.dialog = None;
                app.confirm = None;
                app.menu = None;
                app.wl.ed.picker = None;
                app.pl.close_menu();
                let acts = self.plan[self.at].actions.clone();
                for (k, v) in &acts {
                    self.apply(app, ctx, k, v);
                }
                self.started = Some(now);
            }
            Some(t0) if !self.asked && now - t0 > self.wait => {
                let slot = self.slot.clone();
                ctx.request_screenshot(move |img| {
                    if let Ok(mut s) = slot.lock() {
                        *s = Some(img);
                    }
                });
                self.asked = true;
            }
            _ => {}
        }
    }

    fn apply(&mut self, app: &mut App, ctx: &Context, k: &str, v: &str) {
        let now = ctx.input(|i| i.time);
        match k {
            "theme" => app.set_theme(ctx, if v == "dark" { crate::settings::Theme::Dark } else { crate::settings::Theme::Light }),
            "size" => {
                if let Some((w, h)) = v.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))) {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(w, h)));
                    self.wait = self.wait.max(1.8);
                }
            }
            "page" => {
                let p = match v {
                    "sales" => Page::Sales,
                    "warranty" => Page::Warranty,
                    "prices" => Page::Prices,
                    _ => Page::Events,
                };
                app.set_page(ctx, p);
            }
            "dialog" => {
                let d = match v {
                    "new" => DialogKind::New,
                    "shops" => DialogKind::Shops,
                    "history" => DialogKind::History,
                    _ => DialogKind::Settings,
                };
                app.open(ctx, d);
            }
            "entry" => {
                if let Some(r) = app.view.first().cloned() {
                    app.open_entry(ctx, r.ev.id, None, false);
                }
            }
            "ask" => {
                if v == "move" {
                    if let Some(r) = app.view.first().cloned() {
                        app.ask(ctx, "Move #1 to Liton?".into(), "Move", false, super::ConfirmRun::Move { id: r.ev.id, shop: "Liton".into() });
                    }
                } else if let Some(r) = app.view.first().cloned() {
                    app.ask_delete(ctx, vec![r.ev.id]);
                }
            }
            "menu" => {
                let pill = app.view.first().map(|r| r.ev.shop_id).filter(|_| v == "pill");
                app.menu = Some((if let Some(id) = pill { Menu::Pill(id) } else if v == "sort" { Menu::Sort } else { Menu::Shop }, now));
                app.menu_anchor = if v == "sort" { app.sort_btn_rect } else { app.shop_btn_rect };
                app.menu_list = super::shoplist::ShopList::new("menu-shops");
            }
            "filter" => {
                let id = app.model.shops.iter().find(|s| s.name.eq_ignore_ascii_case(v)).map(|s| s.id);
                let s = app.sort;
                app.set_filter(id, s);
            }
            "product" => {
                let p = if v == "edit" { app.pm.products.first().cloned() } else { None };
                app.open_product(ctx, p.as_ref());
            }
            "picker" => {
                app.wl.ed.shots_picker = Some(v == "date");
                self.wait = self.wait.max(1.6);
            }
            "toasts" => {
                use super::overlay::{ToastKind, ToastOpts};
                for (title, kind) in [("#2051 marked as sold", ToastKind::Success), ("#2050 deleted", ToastKind::Delete), ("#2049 unmarked", ToastKind::Info), ("Couldn't save", ToastKind::Error)] {
                    app.toast(ctx, title, ToastOpts { kind, ..Default::default() });
                }
            }
            "hide" => {
                app.settings.hidden_pages = v.split('+').filter(|s| !s.is_empty()).map(str::to_string).collect();
                app.save_settings();
            }
            "wait" => self.wait = v.parse().unwrap_or(self.wait),
            // Press the page's floating button (with a short `wait`, catches the search glide).
            "fab" => app.fab_press(ctx),
            "scroll" => app.shot_scroll = v.parse().ok(),
            "grid" | "group" | "types" | "inline" | "quick" | "pdialog" | "q" | "conceal" => super::prices::PricesUi::shot(app, ctx, k, v),
            _ => {}
        }
    }
}

// ── A small PNG writer (stored deflate blocks; no dependencies) ──────────────

fn crc32(data: &[u8], mut c: u32) -> u32 {
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let c = crc32(data, crc32(kind, 0xFFFF_FFFF)) ^ 0xFFFF_FFFF;
    out.extend_from_slice(&c.to_be_bytes());
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> std::io::Result<()> {
    let (w, h) = (img.resolution()[0], img.resolution()[1]);
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let c = img.pixels()[y * w + x];
            raw.extend_from_slice(&[c.r(), c.g(), c.b()]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, blk) in blocks.iter().enumerate() {
        z.push(if i + 1 == blocks.len() { 1 } else { 0 });
        let n = blk.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(blk);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    std::fs::File::create(path)?.write_all(&out)
}
