//! Searchable shop list (ShopList.tsx): most-used first, arrow keys move, Enter picks,
//! "Add “…”" when the typed name doesn't exist.

use egui::{pos2, vec2, Id, Key, Modifiers, Sense, Ui};

use super::icons::Icon;
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Input};
use super::App;
use crate::db::Shop;

#[derive(Clone, Debug)]
pub enum Pick {
    /// id, name, colour
    Shop(i64, String, String),
    New(String),
    All,
}

#[derive(Clone, Copy)]
pub enum Selected {
    /// The top bar filter: None = "All shops".
    Filter(Option<i64>),
    Shop(i64),
    Nothing,
}

pub struct ShopList {
    id: Id,
    q: String,
    active: usize,
    scroll_active: bool,
    focus: bool,
}

impl Default for ShopList {
    fn default() -> Self {
        ShopList::new("shoplist")
    }
}

enum Opt<'a> {
    All,
    Shop(&'a Shop),
    New(String),
}

impl ShopList {
    pub fn new(salt: &str) -> ShopList {
        ShopList { id: Id::unique(salt), q: String::new(), active: 0, scroll_active: false, focus: true }
    }

    /// Draws the list; returns a pick.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, shops: &[Shop], selected: Selected, allow_create: bool, with_all: bool, placeholder: &str, max_h: f32) -> Option<Pick> {
        let k = t();
        let width = ui.available_width();
        let needle = self.q.trim().to_lowercase();
        let mut opts: Vec<Opt> = Vec::new();
        if with_all && needle.is_empty() {
            opts.push(Opt::All);
        }
        for s in App::ranked_shops(shops) {
            if needle.is_empty() || s.name.to_lowercase().contains(&needle) {
                opts.push(Opt::Shop(s));
            }
        }
        if allow_create && !needle.is_empty() && !shops.iter().any(|s| s.name.to_lowercase() == needle) {
            opts.push(Opt::New(self.q.trim().to_owned()));
        }

        // Search field (autofocused). Arrow keys and Enter are read before it sees them.
        let search_id = self.id.with("q");
        w::take_focus(ui, &mut self.focus, search_id);
        let focused = ui.memory(|m| m.has_focus(search_id));
        let mut pick = None;
        if focused && !opts.is_empty() {
            let (down, up, enter) = ui.input_mut(|i| {
                (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter))
            });
            if down {
                self.active = (self.active + 1).min(opts.len() - 1);
                self.scroll_active = true;
            }
            if up {
                self.active = self.active.saturating_sub(1);
                self.scroll_active = true;
            }
            if enter {
                pick = opts.get(self.active.min(opts.len() - 1)).map(to_pick);
            }
        } else if focused {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let (sr, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let before = self.q.clone();
        Input::new(search_id, &mut self.q).placeholder(placeholder).icon(Icon::Search).show_at(ui, sr);
        if self.q != before {
            self.active = 0;
            self.scroll_active = true;
        }
        ui.add_space(4.0);

        // Options.
        self.active = self.active.min(opts.len().saturating_sub(1));
        let list_h = if opts.is_empty() { 0.0 } else { (opts.len() as f32 * 29.0 - 1.0).min(max_h) };
        if opts.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(width, 12.0 + 15.0 + 12.0), Sense::hover());
            let g = w::text(ui, "No shop matches", font(size::SM, 400), k.text_tertiary);
            w::put_left(ui.painter(), &g, r.left() + 8.0, r.center().y, k.text_tertiary);
            return pick;
        }
        let scroll_active = std::mem::take(&mut self.scroll_active);
        let mut hovered = None;
        egui::ScrollArea::vertical().id_salt(self.id.with("opts")).max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            for (i, o) in opts.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                if resp.hovered() && ui.input(|inp| inp.pointer.delta() != egui::Vec2::ZERO) {
                    hovered = Some(i);
                }
                if scroll_active && i == self.active {
                    ui.scroll_to_rect(r, None);
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let a = w::anim(ui, self.id.with(("h", i)), i == self.active, w::T_FAST);
                w::fill(ui.painter(), r, 6.0, super::theme::fade(k.menu_hover, a));
                let is_sel = match (o, selected) {
                    (Opt::All, Selected::Filter(None)) => true,
                    (Opt::Shop(s), Selected::Filter(Some(id))) | (Opt::Shop(s), Selected::Shop(id)) => s.id == id,
                    _ => false,
                };
                let fg = if is_sel { k.accent } else { k.text_primary };
                let p = ui.painter();
                let mut x = r.left() + 8.0;
                match o {
                    Opt::All => {
                        let g = w::text(ui, "All shops", font(size::BASE, 400), fg);
                        w::put_left(p, &g, x, r.center().y, fg);
                    }
                    Opt::Shop(s) => {
                        w::dot(p, pos2(x + 4.5, r.center().y), w::shop_color(&s.color));
                        x += 9.0 + 10.0;
                        let cnt = w::text(ui, &s.total_events.to_string(), num(size::XS, 400), k.text_tertiary);
                        let cx = r.right() - 8.0 - cnt.size().x;
                        w::put_left(p, &cnt, cx, r.center().y, k.text_tertiary);
                        let g = w::trunc(ui, &s.name, font(size::BASE, 400), fg, cx - 10.0 - x);
                        w::put_left(p, &g, x, r.center().y, fg);
                    }
                    Opt::New(name) => {
                        w::icon(p, pos2(x + 7.0, r.center().y), 14.0, Icon::Plus, k.text_secondary);
                        x += 14.0 + 10.0;
                        let g = w::trunc(ui, &format!("Add “{name}”"), font(size::BASE, 400), fg, r.right() - 8.0 - x);
                        w::put_left(p, &g, x, r.center().y, fg);
                    }
                }
                if resp.clicked() {
                    pick = Some(to_pick(o));
                }
            }
        });
        if let Some(h) = hovered {
            self.active = h;
        }
        pick
    }
}

fn to_pick(o: &Opt) -> Pick {
    match o {
        Opt::All => Pick::All,
        Opt::Shop(s) => Pick::Shop(s.id, s.name.clone(), s.color.clone()),
        Opt::New(n) => Pick::New(n.clone()),
    }
}
