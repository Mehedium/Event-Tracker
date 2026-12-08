//! Backup & export dialog. File dialogs and the colour picker run on their own threads,
//! parented to the window, and answer through the app channel.

use std::path::PathBuf;

use crossbeam_channel::Sender;
use egui::{pos2, vec2, Context, Id, Rect, Sense};

use super::icons::Icon;
use super::overlay::{self, ModalSpec, Phase};
use super::theme::{font, mono, size, t};
use super::widgets::{self as w, Btn};
use super::{App, Then};
use crate::worker::{ExportKind, Op};
use crate::Msg;

#[derive(Clone, Copy, Debug)]
pub enum PickFor {
    Export(ExportKind),
    Import,
    Restore,
}

#[derive(Default)]
pub struct DataUi {
    /// The running job (buttons are disabled while one runs).
    pub busy: Option<&'static str>,
}

/// The native window handle, for parenting dialogs.
pub fn hwnd_of(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// A window handle that can cross threads (it's just a number until a dialog uses it).
struct Parent(isize);

impl raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let nz = std::num::NonZeroIsize::new(self.0).ok_or(raw_window_handle::HandleError::Unavailable)?;
        let raw = raw_window_handle::RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(nz));
        // SAFETY: the window outlives the dialog (the dialog is modal to it).
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

impl raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

/// label, icon, busy key, what it picks.
type DataBtn = (&'static str, Icon, &'static str, PickFor);

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

fn pick(hwnd: Option<isize>, tx: Sender<Msg>, what: PickFor) {
    std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            let mut d = rfd::FileDialog::new();
            if let Some(h) = hwnd {
                d = d.set_parent(&Parent(h));
            }
            let path = match what {
                PickFor::Export(ExportKind::Csv) => d.set_file_name(format!("event_tracker_{}.csv", stamp())).add_filter("CSV", &["csv"]).save_file(),
                PickFor::Export(ExportKind::Json) => d.set_file_name(format!("event_tracker_{}.json", stamp())).add_filter("JSON", &["json"]).save_file(),
                PickFor::Export(ExportKind::Db) => d.set_file_name(format!("tracker_backup_{}.db", stamp())).add_filter("SQLite database", &["db"]).save_file(),
                PickFor::Import => d.add_filter("JSON", &["json"]).pick_file(),
                PickFor::Restore => d.add_filter("SQLite database", &["db", "sqlite"]).pick_file(),
            };
            let _ = tx.send(Msg::Picked(what, path));
            crate::wake();
        })
        .ok();
}

/// The native colour dialog (what `<input type="color">` opened), on its own thread.
pub fn pick_color(hwnd: Option<isize>, tx: Sender<Msg>, shop: i64, current: String) {
    std::thread::Builder::new()
        .name("color-dialog".into())
        .spawn(move || {
            if let Some(hex) = choose_color(hwnd, &current) {
                let _ = tx.send(Msg::Color(shop, hex));
                crate::wake();
            }
        })
        .ok();
}

#[cfg(windows)]
fn choose_color(hwnd: Option<isize>, current: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    let c = w::hex(current).unwrap_or(egui::Color32::BLACK);
    let mut custom = [0x00FF_FFFFu32; 16];
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd.map_or(std::ptr::null_mut(), |h| h as _),
        hInstance: std::ptr::null_mut(),
        rgbResult: (c.r() as u32) | ((c.g() as u32) << 8) | ((c.b() as u32) << 16),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_ANYCOLOR | CC_FULLOPEN | CC_RGBINIT,
        lCustData: 0,
        lpfnHook: None,
        lpTemplateName: std::ptr::null(),
    };
    // SAFETY: a fully initialised struct whose pointers outlive the call.
    if unsafe { ChooseColorW(&mut cc) } == 0 {
        return None;
    }
    let v = cc.rgbResult;
    Some(format!("#{:02X}{:02X}{:02X}", v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF))
}

#[cfg(not(windows))]
fn choose_color(_hwnd: Option<isize>, _current: &str) -> Option<String> {
    None
}

impl App {
    pub(super) fn on_picked(&mut self, what: PickFor, path: Option<PathBuf>) {
        let Some(path) = path else {
            self.data.busy = None;
            return;
        };
        match what {
            PickFor::Export(kind) => self.run(Op::Export { kind, path }, Then::Export),
            PickFor::Import => self.run(Op::ImportJson { path }, Then::Import),
            PickFor::Restore => {
                let backups = self.paths.backups();
                self.run(Op::Restore { path, backups }, Then::Restore);
            }
        }
    }

    pub(super) fn on_color(&mut self, shop: i64, hex: String) {
        if let Some(s) = self.model.shops.iter().find(|s| s.id == shop) {
            let name = s.name.clone();
            self.run(Op::UpdateShop { id: shop, name, color: hex }, Then::UpdateShop { rename: false });
        }
    }

    pub(super) fn data_dialog(&mut self, ctx: &Context, phase: Phase) -> bool {
        let k = t();
        let busy = self.data.busy.is_some();
        let mut start: Option<(&'static str, PickFor)> = None;
        let mut open_folder = false;
        let dir = self.data_dir().display().to_string();
        let narrow = ctx.content_rect().width() < 760.0;
        let out = overlay::modal(
            ctx,
            ModalSpec { id: Id::unique("dlg-data"), width: 520.0, phase, confirm: false, body_height: None, icon: None, title: "Backup & export" },
            None,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let width = ui.available_width();
                let rows: [(&str, &[DataBtn]); 4] = [
                    ("Export", &[("CSV", Icon::FileText, "csv", PickFor::Export(ExportKind::Csv)), ("JSON", Icon::Braces, "json", PickFor::Export(ExportKind::Json))]),
                    ("Backup", &[("Save a copy", Icon::Database, "db", PickFor::Export(ExportKind::Db))]),
                    ("Import from JSON", &[("Choose file", Icon::Upload, "import", PickFor::Import)]),
                    ("Restore a backup", &[("Choose file", Icon::Restore, "restore", PickFor::Restore)]),
                ];
                for (ri, (label, btns)) in rows.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
                    if ri > 0 {
                        w::divider(ui.painter(), r.left(), r.right(), r.top() - 1.0);
                    }
                    let g = w::text(ui, label, font(size::BASE, 500), k.text_primary);
                    w::put_left(ui.painter(), &g, r.left(), r.center().y, k.text_primary);
                    let mut x = r.right();
                    for (bl, icon, key, what) in btns.iter().rev() {
                        let b = Btn::new(bl).icon(*icon, 15.0).enabled(!busy);
                        let bw = b.measure(ui);
                        let br = Rect::from_min_size(pos2(x - bw, r.center().y - 15.0), vec2(bw, 30.0));
                        if b.id(("data", *key)).show_at(ui, br).clicked() {
                            start = Some((key, *what));
                        }
                        x = br.left() - 8.0;
                    }
                }
                // Data folder: path (mono, cut to fit, full path in a tooltip) and Open.
                let h = if narrow { 46.0 + 20.0 } else { 46.0 };
                let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                w::divider(ui.painter(), r.left(), r.right(), r.top() - 1.0);
                let cy = r.top() + 23.0;
                let g = w::text(ui, "Data folder", font(size::BASE, 500), k.text_primary);
                w::put_left(ui.painter(), &g, r.left(), cy, k.text_primary);
                let b = Btn::new("Open").icon(Icon::Folder, 15.0);
                let bw = b.measure(ui);
                let br = Rect::from_min_size(pos2(r.right() - bw, cy - 15.0), vec2(bw, 30.0));
                if b.id("data-open").show_at(ui, br).clicked() {
                    open_folder = true;
                }
                let f = mono(10.34);
                let (vx, vy, vmax) = if narrow { (r.left(), r.bottom() - 14.0, width) } else { (0.0, cy, 240.0f32.min(br.left() - 8.0 - (r.left() + g.size().x + 8.0))) };
                let vg = w::trunc(ui, &dir, f, k.text_secondary, vmax);
                let vx = if narrow { vx } else { br.left() - 8.0 - vg.size().x };
                let vr = Rect::from_min_size(pos2(vx, vy - vg.size().y / 2.0), vg.size());
                ui.painter().galley(vr.min, vg, k.text_secondary);
                let vresp = ui.interact(vr, Id::unique("data-dir"), Sense::hover());
                w::tip(&vresp, &dir, None);
            },
            None,
        );
        if let Some((key, what)) = start {
            self.data.busy = Some(key);
            pick(self.hwnd, self.tx.clone(), what);
        }
        if open_folder {
            if let Err(e) = std::process::Command::new("explorer").arg(&self.paths.data_dir).spawn() {
                self.error(ctx, "That didn't work", &e.to_string());
            }
        }
        out.close
    }
}
