//! Settings: the business name, which page tabs show (portal on), and (revealed by clicking the version five times) the
//! Firestore portal: project, keys and Google sign-in, behind a switch that only shows or
//! hides them (the portal keeps running either way).

use egui::{pos2, vec2, Align, Context, Id, Layout, Rect, Sense, Ui};

use super::dialogs::field_label;
use super::overlay::{self, ModalSpec, Phase};
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Btn, Input, Kind};
use super::{App, Page};
use crate::portal::PCmd;
use crate::settings::PortalSettings;

#[derive(Default)]
pub struct SettingsUi {
    pub name: String,
    pub portal: PortalSettings,
    clicks: Vec<f64>,
    focus_name: bool,
}

impl SettingsUi {
    pub fn open(s: &crate::settings::Settings) -> SettingsUi {
        SettingsUi { name: s.business_name.clone(), portal: s.portal.clone(), clicks: vec![], focus_name: true }
    }
}

enum Act {
    Name,
    ToggleTab(Page),
    Done,
    Unlock,
    TogglePortal,
    SignIn,
    CancelSignIn,
    SignOut,
}

impl App {
    pub(super) fn settings_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let acts: std::cell::RefCell<Vec<Act>> = Default::default();
        let now = ctx.input(|i| i.time);
        let pm = self.pm.clone();
        let unlocked = self.settings.portal.unlocked;
        let hidden = self.settings.portal.setup_hidden;
        // Tabs to pick from: only with the portal on (otherwise Events is the only page).
        let tabs: Vec<(Page, bool)> = if self.portal_on() { Page::ALL.into_iter().map(|p| (p, !self.settings.page_hidden(p.key()))).collect() } else { vec![] };
        let shown = tabs.iter().filter(|t| t.1).count();
        let st = &mut self.settings_ui;
        let version = crate::updater::current_version();
        let mut footer = |ui: &mut Ui| {
            // The version: five quick clicks reveal the portal section.
            let g = w::text(ui, &format!("Version {version}"), num(size::XS, 400), k.text_tertiary);
            let (r, resp) = ui.allocate_exact_size(g.size() + vec2(0.0, 8.0), Sense::click());
            ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, k.text_tertiary);
            if resp.clicked() && !unlocked {
                acts.borrow_mut().push(Act::Unlock);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Btn::new("Done").kind(Kind::Primary).show(ui).clicked() {
                    acts.borrow_mut().push(Act::Done);
                }
            });
        };
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-settings"), width: 460.0, phase, confirm: false, body_height: None, icon: None, title: "Settings" },
            None,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 6.0;
                field_label(ui, "Business name");
                let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                let id = Id::unique("set-name");
                w::take_focus(ui, &mut st.focus_name, id);
                let o = Input::new(id, &mut st.name).placeholder("Event Tracker").show_at(ui, r);
                if o.changed || o.enter {
                    acts.borrow_mut().push(Act::Name);
                }

                if !tabs.is_empty() {
                    ui.add_space(8.0);
                    field_label(ui, "Tabs");
                    // Two to a row, in tab order; the last one shown can't be switched off.
                    let col = (width / 2.0).floor();
                    for pair in tabs.chunks(2) {
                        let (row, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                        for (i, &(page, on)) in pair.iter().enumerate() {
                            let cell = Rect::from_min_size(pos2(row.left() + col * i as f32, row.top()), vec2(col, 30.0));
                            let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(Layout::left_to_right(Align::Center)));
                            if w::switch_row(&mut cu, Id::unique(("tab-on", page.key())), on, page.label(), !(on && shown == 1)).clicked() {
                                acts.borrow_mut().push(Act::ToggleTab(page));
                            }
                        }
                    }
                }

                if unlocked {
                    ui.add_space(14.0);
                    w::divider(ui.painter(), ui.max_rect().left(), ui.max_rect().left() + width, ui.cursor().top() - 7.0);
                    if w::switch_row(ui, Id::unique("portal-on"), !hidden, "Portal setup", true).clicked() {
                        acts.borrow_mut().push(Act::TogglePortal);
                    }
                    if hidden {
                        return;
                    }
                    let fields: [(&str, &str, bool); 4] = [
                        ("Project ID", "my-project-id", false),
                        ("Web API key", "AIza…", true),
                        ("OAuth client ID (Desktop app)", "…apps.googleusercontent.com", false),
                        ("OAuth client secret", "", true),
                    ];
                    for (i, (label, ph, secret)) in fields.iter().enumerate() {
                        field_label(ui, label);
                        let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                        let v = match i {
                            0 => &mut st.portal.project_id,
                            1 => &mut st.portal.api_key,
                            2 => &mut st.portal.client_id,
                            _ => &mut st.portal.client_secret,
                        };
                        Input::new(Id::unique(("portal-f", i)), v).placeholder(ph).password(*secret).show_at(ui, r);
                    }
                    ui.add_space(4.0);
                    // Account row: who is signed in, or the sign-in button.
                    let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                    let configured = st.portal.configured();
                    if pm.signing_in {
                        let g = w::text(ui, "Waiting for the browser…", font(size::SM, 400), k.text_secondary);
                        w::put_left(ui.painter(), &g, r.left(), r.center().y, k.text_secondary);
                        let b = Btn::new("Cancel").sm();
                        let bw = b.measure(ui);
                        if b.id("portal-cancel").show_at(ui, Rect::from_min_size(pos2(r.right() - bw, r.center().y - 13.0), vec2(bw, 26.0))).clicked() {
                            acts.borrow_mut().push(Act::CancelSignIn);
                        }
                    } else if let Some(a) = &pm.account {
                        let who = if a.email.is_empty() { a.name.clone() } else { a.email.clone() };
                        let g = w::trunc(ui, &format!("Signed in as {who}"), font(size::SM, 400), k.text_secondary, width - 100.0);
                        w::put_left(ui.painter(), &g, r.left(), r.center().y, k.text_secondary);
                        let b = Btn::new("Sign out").sm().kind(Kind::Ghost);
                        let bw = b.measure(ui);
                        if b.id("portal-out").show_at(ui, Rect::from_min_size(pos2(r.right() - bw, r.center().y - 13.0), vec2(bw, 26.0))).clicked() {
                            acts.borrow_mut().push(Act::SignOut);
                        }
                    } else {
                        let b = Btn::new("Sign in with Google").sm().enabled(configured);
                        let bw = b.measure(ui);
                        if b.id("portal-in").show_at(ui, Rect::from_min_size(pos2(r.left(), r.center().y - 13.0), vec2(bw, 26.0))).clicked() {
                            acts.borrow_mut().push(Act::SignIn);
                        }
                    }
                    if let (Some(e), false) = (&pm.error, pm.signing_in) {
                        if pm.account.is_none() {
                            super::dialogs::field_error(ui, e);
                        }
                    }
                }
            },
            Some(&mut footer),
        );
        let mut close = out.close;
        for a in acts.into_inner() {
            match a {
                Act::Done => close = true,
                Act::Name => {
                    let name = self.settings_ui.name.trim().to_string();
                    if name != self.settings.business_name {
                        self.settings.business_name = name;
                        self.save_settings();
                    }
                }
                Act::ToggleTab(page) => {
                    let key = page.key();
                    let more_than_one = self.pages().len() > 1;
                    let h = &mut self.settings.hidden_pages;
                    if h.iter().any(|k| k == key) {
                        h.retain(|k| k != key);
                    } else if more_than_one {
                        h.push(key.to_string());
                    }
                    self.save_settings();
                }
                Act::Unlock => {
                    let c = &mut self.settings_ui.clicks;
                    c.retain(|t| now - *t < 3.0);
                    c.push(now);
                    if c.len() >= 5 {
                        self.settings.portal.unlocked = true;
                        self.settings_ui.portal.unlocked = true;
                        self.save_settings();
                    }
                }
                Act::TogglePortal => {
                    self.settings_ui.portal.setup_hidden = !self.settings.portal.setup_hidden;
                    self.apply_portal_settings();
                }
                Act::SignIn => {
                    self.apply_portal_settings();
                    self.portal.send(PCmd::SignIn);
                }
                Act::CancelSignIn => self.portal.cancel_sign_in(),
                Act::SignOut => self.portal.send(PCmd::SignOut),
            }
        }
        if close {
            // Closing keeps what was typed.
            self.apply_portal_settings();
        }
        close
    }

    /// Store the typed portal values and hand them to the portal thread.
    fn apply_portal_settings(&mut self) {
        let mut p = self.settings_ui.portal.clone();
        p.project_id = p.project_id.trim().to_string();
        p.api_key = p.api_key.trim().to_string();
        p.client_id = p.client_id.trim().to_string();
        p.client_secret = p.client_secret.trim().to_string();
        p.unlocked = self.settings.portal.unlocked;
        p.enabled = true;
        if p != self.settings.portal {
            // Showing or hiding the setup changes nothing about the connection.
            let hidden_only = PortalSettings { setup_hidden: self.settings.portal.setup_hidden, ..p.clone() } == self.settings.portal;
            self.settings.portal = p.clone();
            self.save_settings();
            if !hidden_only {
                self.portal.send(PCmd::Configure(p));
            }
        }
    }
}
