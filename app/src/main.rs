#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod format;
mod instance;
mod paths;
mod portal;
mod settings;
mod ui;
mod updater;
#[cfg(windows)]
mod wincred;
mod worker;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use settings::{Settings, WindowState};

/// The app's name outside the app (window and taskbar title), for every install.
const APP_NAME: &str = "PMCET";

/// Everything that reaches the UI thread from elsewhere.
pub enum Msg {
    Db(worker::Msg),
    Update(ui::updates::UpdateMsg),
    /// A file dialog finished: the chosen path (None = cancelled).
    Picked(ui::data::PickFor, Option<std::path::PathBuf>),
    /// The colour dialog picked a colour for a shop.
    Color(i64, String),
    /// Another launch asked this window to come forward.
    Activate,
    /// The portal thread (sync results, write results, a fresh model).
    Portal(portal::PMsg),
}

static CTX: OnceLock<egui::Context> = OnceLock::new();

/// Any thread: wake the UI so it drains its channel.
pub fn wake() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

pub fn fatal(msg: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (text, title) = (w(msg), w("PMCET"));
        // SAFETY: NUL-terminated buffers that outlive the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    }
    eprintln!("{msg}");
}

/// What the app needs to start, handed over once the window exists.
pub struct Boot {
    pub paths: paths::Paths,
    pub db: db::Db,
    pub just_updated: Option<serde_json::Value>,
    pub settings: Settings,
    pub window: Option<WindowState>,
    pub frozen: Arc<AtomicBool>,
    pub tx: crossbeam_channel::Sender<Msg>,
    pub rx: crossbeam_channel::Receiver<Msg>,
}

fn main() {
    // A copy started by an update waits for the old one to exit first.
    updater::wait_for_predecessor();

    // One window: a second launch brings the first one forward and leaves. A screenshot run
    // (development only, its own data folder, quits by itself) runs beside an open copy.
    let instance = if std::env::var_os("PMCET_SHOTS").is_some() {
        None
    } else {
        let Some(i) = instance::claim() else {
            instance::signal_existing();
            return;
        };
        Some(i)
    };

    let paths = paths::Paths::resolve();
    updater::cleanup_leftovers(&paths.exe);
    let db = match db::Db::open(&paths.db()) {
        Ok(db) => db,
        Err(e) => {
            fatal(&format!("Couldn't open the database at {}:\n\n{e}", paths.db().display()));
            return;
        }
    };
    let just_updated = updater::take_marker(&paths);
    let settings = Settings::load();
    let window = WindowState::load();
    let (tx, rx) = crossbeam_channel::unbounded();
    if let Some(i) = instance {
        i.listen(tx.clone());
    }

    let boot = Rc::new(RefCell::new(Some(Boot { paths, db, just_updated, settings: settings.clone(), window, frozen: Default::default(), tx, rx })));

    let mut result = run(eframe::Renderer::Glow, &settings, window, boot.clone());
    if result.is_err() && boot.borrow().is_some() {
        // OpenGL didn't come up (old driver, remote session): try Direct3D through wgpu.
        result = run(eframe::Renderer::Wgpu, &settings, window, boot);
    }
    if let Err(e) = result {
        fatal(&format!("PMCET couldn't start:\n\n{e}"));
    }
}

fn run(renderer: eframe::Renderer, settings: &Settings, window: Option<WindowState>, boot: Rc<RefCell<Option<Boot>>>) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1220.0, 780.0])
        .with_min_inner_size([940.0, 600.0])
        .with_drag_and_drop(false)
        .with_visible(false)
        .with_app_id("com.pmcomputers.eventtracker");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-64.png")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let mut centered = true;
    if let Some(w) = window {
        if let Some(scale) = instance::scale_at(w.x + 40, w.y + 20) {
            viewport = viewport
                .with_inner_size([w.width as f32 / scale, w.height as f32 / scale])
                .with_position([w.x as f32 / scale, w.y as f32 / scale]);
            centered = false;
        } else {
            let scale = instance::system_scale();
            viewport = viewport.with_inner_size([w.width as f32 / scale, w.height as f32 / scale]);
        }
        viewport = viewport.with_maximized(w.maximized);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer,
        centered,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        persist_window: false,
        system_font_fallback: false,
        ..Default::default()
    };
    let theme = settings.theme;
    eframe::run_native(
        "PMCET",
        options,
        Box::new(move |cc| {
            let _ = CTX.set(cc.egui_ctx.clone());
            let boot = boot.borrow_mut().take().ok_or("already started")?;
            ui::theme::install(&cc.egui_ctx, theme);
            Ok(Box::new(ui::App::new(cc, boot)))
        }),
    )
}
