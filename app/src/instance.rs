//! Single instance and monitor DPI helpers (Windows).
//!
//! The first launch owns a named mutex and waits on a named event; a second launch sets the
//! event (after allowing the first to take the foreground) and exits. The first one then
//! un-minimizes, shows and focuses its window, as the Tauri single-instance plugin did.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, POINT};
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    const MUTEX: &str = "Local\\PMCET-EventTracker-instance";
    const EVENT: &str = "Local\\PMCET-EventTracker-show";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct Instance {
        _mutex: HANDLE,
        event: HANDLE,
    }

    // The handles are process-wide kernel objects.
    unsafe impl Send for Instance {}

    pub fn claim() -> Option<Instance> {
        let (m, e) = (wide(MUTEX), wide(EVENT));
        // SAFETY: NUL-terminated names; handles live for the whole process.
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 1, m.as_ptr());
            if mutex.is_null() {
                return Some(Instance { _mutex: mutex, event: std::ptr::null_mut() });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(mutex);
                return None;
            }
            let event = CreateEventW(std::ptr::null(), 0, 0, e.as_ptr());
            Some(Instance { _mutex: mutex, event })
        }
    }

    impl Instance {
        pub fn listen(self, tx: crossbeam_channel::Sender<crate::Msg>) {
            if self.event.is_null() {
                return;
            }
            std::thread::Builder::new()
                .name("instance".into())
                .spawn(move || {
                    // Move the whole Instance in (not just its fields), so the handles live here.
                    let inst = self;
                    loop {
                        // SAFETY: a valid event handle owned by `inst`, kept alive by this thread.
                        unsafe { WaitForSingleObject(inst.event, INFINITE) };
                        if tx.send(crate::Msg::Activate).is_err() {
                            return;
                        }
                        crate::wake();
                    }
                })
                .ok();
        }
    }

    pub fn signal_existing() {
        let e = wide(EVENT);
        // SAFETY: plain Win32 calls on a NUL-terminated name.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, e.as_ptr());
            if !h.is_null() {
                SetEvent(h);
                CloseHandle(h);
            }
        }
    }

    /// Scale factor of the monitor under a physical point, or None if no monitor is there.
    pub fn scale_at(x: i32, y: i32) -> Option<f32> {
        // SAFETY: plain Win32 calls with out-pointers to locals.
        unsafe {
            let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL);
            if mon.is_null() {
                return None;
            }
            let (mut dx, mut dy) = (0u32, 0u32);
            if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0 {
                Some(dx as f32 / 96.0)
            } else {
                Some(system_scale())
            }
        }
    }

    pub fn system_scale() -> f32 {
        // SAFETY: no arguments.
        let dpi = unsafe { GetDpiForSystem() };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Instance;
    pub fn claim() -> Option<Instance> {
        Some(Instance)
    }
    impl Instance {
        pub fn listen(self, _tx: crossbeam_channel::Sender<crate::Msg>) {}
    }
    pub fn signal_existing() {}
    pub fn scale_at(_x: i32, _y: i32) -> Option<f32> {
        Some(1.0)
    }
    pub fn system_scale() -> f32 {
        1.0
    }
}

pub use imp::*;
