//! Updates dialog and the update check / install flow (UpdatesDialog.tsx). Every network
//! call and file write runs on a worker thread; results come back as `UpdateMsg`s.

use egui::{pos2, vec2, Align, Context, Id, Layout, Rect, Sense, Ui};

use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase, ToastAction, ToastKind, ToastOpts};
use super::theme::{font, num, size, t};
use super::widgets::{self as w, Btn, Kind};
use super::App;
use crate::updater::{self, Check, Status};
use crate::worker::Cmd;
use crate::Msg;

pub enum UpdateMsg {
    Checked { check: Check, quiet: bool },
    Progress(u64, u64),
    Failed(String),
    Installed,
}

#[derive(Default)]
pub struct UpdatesUi {
    pub check: Option<Check>,
    /// A check is in flight (only one at a time).
    pub checking: bool,
    pub busy: bool,
    /// Bytes received / total (0 = unknown) while installing.
    pub progress: Option<(u64, u64)>,
}

fn send(tx: &crossbeam_channel::Sender<Msg>, m: UpdateMsg) {
    let _ = tx.send(Msg::Update(m));
    crate::wake();
}

impl App {
    /// Ask GitHub for the latest release. `quiet` (the startup check) only speaks up when there is one.
    pub(super) fn check_updates(&mut self, quiet: bool) {
        if !quiet {
            self.upd.busy = true;
        }
        if self.upd.checking {
            return;
        }
        self.upd.checking = true;
        let (up, tx, dir) = (self.updater.clone(), self.tx.clone(), self.paths.exe_dir.clone());
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let check = up.check(crate::paths::writable(&dir));
                send(&tx, UpdateMsg::Checked { check, quiet });
            })
            .ok();
    }

    fn install_update(&mut self) {
        self.upd.progress = Some((0, 0));
        let (up, tx, db, paths) = (self.updater.clone(), self.tx.clone(), self.db.clone(), self.paths.clone());
        std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || {
                let tx2 = tx.clone();
                let db2 = db.clone();
                let backups = paths.backups();
                let res = up.install(
                    &paths,
                    move || {
                        // Flush + back up on the DB thread, which then refuses every later write.
                        let (rtx, rrx) = crossbeam_channel::bounded(1);
                        db2.send(Cmd::PrepareForUpdate { version: updater::current_version().into(), backups, reply: rtx }).map_err(|_| "Database is busy.".to_string())?;
                        rrx.recv().map_err(|_| "Database is busy.".to_string())?
                    },
                    move |got, total| send(&tx2, UpdateMsg::Progress(got, total)),
                );
                match res {
                    Ok(_) => send(&tx, UpdateMsg::Installed),
                    Err(e) => {
                        let _ = db.send(Cmd::Unfreeze);
                        send(&tx, UpdateMsg::Failed(e));
                    }
                }
            })
            .ok();
    }

    pub(super) fn on_update(&mut self, ctx: &Context, m: UpdateMsg) {
        match m {
            UpdateMsg::Checked { check, quiet } => {
                self.upd.checking = false;
                self.upd.busy = false;
                let avail = (check.status == Status::Available).then(|| check.latest.clone().unwrap_or_default());
                self.upd.check = Some(check);
                if let (true, Some(v)) = (quiet, avail) {
                    self.toast(ctx, format!("Version {v} is available"), ToastOpts { ms: Some(8000), action: Some(("View".into(), ToastAction::ViewUpdates)), ..Default::default() });
                }
            }
            UpdateMsg::Progress(got, total) => {
                if self.upd.progress.is_some() {
                    self.upd.progress = Some((got, total));
                }
            }
            UpdateMsg::Failed(e) => {
                self.upd.progress = None;
                self.toast(ctx, "Update failed", ToastOpts { kind: ToastKind::Error, body: Some(e), ..Default::default() });
            }
            UpdateMsg::Installed => self.quit_after_update = true,
        }
    }

    pub(super) fn updates_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let installing = self.upd.progress.is_some();
        let check = self.upd.check.clone();
        let busy = self.upd.busy;
        let acts: std::cell::RefCell<Vec<UpAct>> = Default::default();
        let auto = self.settings.check_at_startup;
        let mut footer = |ui: &mut Ui| {
            if w::switch_row(ui, Id::unique("auto-check"), auto, "Check at startup", !installing).clicked() {
                acts.borrow_mut().push(UpAct::ToggleAuto);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &check {
                Some(c) if c.status == Status::Available && c.can_install => {
                    if Btn::new("Install and restart").icon(Icon::Download, 15.0).kind(Kind::Primary).enabled(!installing).show(ui).clicked() {
                        acts.borrow_mut().push(UpAct::Install);
                    }
                }
                Some(c) if c.status == Status::Available && c.url.is_some() => {
                    if Btn::new("Open release page").icon(Icon::External, 15.0).kind(Kind::Primary).show(ui).clicked() {
                        acts.borrow_mut().push(UpAct::OpenPage(c.url.clone().unwrap_or_default()));
                    }
                }
                _ => {
                    if Btn::new("Check again").enabled(!busy).show(ui).clicked() {
                        acts.borrow_mut().push(UpAct::Recheck);
                    }
                }
            });
        };
        let progress = self.upd.progress;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-updates"), width: 480.0, phase, confirm: false, body_height: None, icon: None, title: "Updates" },
            None,
            |ui| {
                let width = ui.available_width();
                // "Version x" + status, on one baseline.
                let current = check.as_ref().map(|c| c.current.clone()).unwrap_or_else(|| updater::current_version().to_string());
                let status = match &check {
                    None => "Checking…".to_string(),
                    Some(_) if busy => "Checking…".to_string(),
                    Some(c) => match c.status {
                        Status::UpToDate => "Up to date".into(),
                        Status::Available => format!("{} is available", c.latest.clone().unwrap_or_default()),
                        Status::NoReleases => "No releases yet".into(),
                        Status::NeedsAuth => "Can't reach the update server".into(),
                        Status::Error => c.message.clone().unwrap_or_else(|| "Couldn't check for updates".into()),
                    },
                };
                let (sf, sc) = match &check {
                    Some(c) if c.status == Status::Available => (font(size::BASE, 400), k.accent),
                    Some(c) if c.status != Status::UpToDate => (font(size::BASE, 400), k.text_secondary),
                    _ => (font(size::XS, 400), k.text_tertiary),
                };
                let vg = w::text(ui, &format!("Version {current}"), num(size::MD, 600), k.text_primary);
                let sg = w::wrapped(ui, &status, sf.clone(), sc, (width - vg.size().x - 10.0).max(60.0), 0, None);
                let line = vg.size().y.max(sg.size().y);
                let (r, _) = ui.allocate_exact_size(vec2(width, line), Sense::hover());
                // Baselines: Inter's ascent is ~0.969 em.
                let base = r.top() + 0.969 * size::MD + (vg.size().y - 1.21 * size::MD) / 2.0;
                ui.painter().galley(pos2(r.left(), r.top()), vg.clone(), k.text_primary);
                let s_top = base - 0.969 * sf.size - (sg.rows.first().map_or(0.0, |_| (sg.size().y / sg.rows.len().max(1) as f32 - 1.21 * sf.size) / 2.0));
                ui.painter().galley(pos2(r.left() + vg.size().x + 10.0, s_top), sg, sc);

                if let Some(c) = check.as_ref().filter(|c| c.status == Status::Available) {
                    if let Some(p) = &c.published_at {
                        let g = w::text(ui, &format!("Released {}", crate::format::date_short(&p.replace('Z', ""))), font(size::XS, 400), k.text_tertiary);
                        let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
                        ui.painter().galley(r.min, g, k.text_tertiary);
                    }
                    if let Some(n) = c.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                        egui::Frame::NONE.fill(k.control_bg).corner_radius(8).inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 10 }).show(ui, |ui| {
                            ui.set_width(width - 24.0);
                            egui::ScrollArea::vertical().id_salt("notes").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                                let mut job = egui::text::LayoutJob::default();
                                let mut fmt = egui::TextFormat::simple(font(size::SM, 400), k.text_primary);
                                fmt.line_height = Some(18.0);
                                job.append(n, 0.0, fmt);
                                job.wrap.max_width = width - 24.0;
                                ui.add(egui::Label::new(job).selectable(true).wrap());
                            });
                        });
                    }
                    if !c.can_install {
                        let g = w::wrapped(ui, "This folder can't be written to, so download the new version from the release page.", font(size::XS, 400), k.text_tertiary, width, 0, None);
                        let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
                        ui.painter().galley(r.min, g, k.text_tertiary);
                    }
                }

                if let Some((got, total)) = progress {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 4.0 + 6.0 + 15.0), Sense::hover());
                    let track = Rect::from_min_size(r.min, vec2(width, 4.0));
                    let p = ui.painter();
                    w::fill(p, track, 2.0, k.track_bg);
                    let pct = if total > 0 { (got as f32 / total as f32).min(1.0) } else { 0.0 };
                    let shown = ui.ctx().animate_value_with_time(Id::unique("upd-progress"), pct, 0.25);
                    if shown > 0.0 {
                        let fr = Rect::from_min_size(track.min, vec2(width * shown, 4.0));
                        super::paint::shadow(p, fr, 2.0, 0.0, 10.0, -1.0, k.accent_a(0.6));
                        super::paint::rounded_mesh(p, fr, 2.0, &|q| super::theme::lerp(k.accent_a(0.85), k.accent, ((q.x - fr.left()) / width.max(1.0)).clamp(0.0, 1.0)));
                    }
                    let label = if total > 0 && got >= total {
                        "Restarting…".to_string()
                    } else if total > 0 {
                        format!("{} of {}", crate::format::megabytes(got), crate::format::megabytes(total))
                    } else {
                        "Downloading…".to_string()
                    };
                    let g = w::text(ui, &label, num(size::XS, 400), k.text_tertiary);
                    p.galley(pos2(r.left(), track.bottom() + 6.0), g, k.text_tertiary);
                }

            },
            Some(&mut footer),
        );
        for a in acts.into_inner() {
            match a {
                UpAct::ToggleAuto => {
                    self.settings.check_at_startup = !self.settings.check_at_startup;
                    self.save_settings();
                }
                UpAct::Install => self.install_update(),
                UpAct::OpenPage(url) => {
                    if !url.starts_with("https://github.com/") {
                        self.error(ctx, "That didn't work", "Not a GitHub link.");
                    } else if let Err(e) = std::process::Command::new("explorer").arg(&url).spawn() {
                        self.error(ctx, "That didn't work", &e.to_string());
                    }
                }
                UpAct::Recheck => self.check_updates(false),
            }
        }
        out.close && !installing
    }
}

enum UpAct {
    ToggleAuto,
    Install,
    OpenPage(String),
    Recheck,
}
