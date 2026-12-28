use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

use crate::constants::{METER_MINI_WINDOW_LABEL, METER_WINDOW_LABEL};
use crate::settings::SettingsManager;

// A tray or shortcut show invalidates any auto-hide already counting down.
static MANUAL_SHOW_REVISION: AtomicU32 = AtomicU32::new(0);

pub fn show_meter_manually(window: &WebviewWindow) -> tauri::Result<()> {
    MANUAL_SHOW_REVISION.fetch_add(1, Ordering::Relaxed);
    window.show()
}

pub fn manual_show_revision() -> u32 {
    MANUAL_SHOW_REVISION.load(Ordering::Relaxed)
}

pub fn ensure_meter_window(app: &AppHandle, mini: bool) -> Result<WebviewWindow> {
    let label = if mini {
        METER_MINI_WINDOW_LABEL
    } else {
        METER_WINDOW_LABEL
    };
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }

    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == label)
        .context("meter window configuration missing")?;
    let settings = app.state::<SettingsManager>().read()?;
    let always_on_top = settings
        .as_ref()
        .is_none_or(|settings| settings.general.always_on_top);

    // Keep the original labels so the window-state plugin restores existing positions.
    // Creation must run in setup or an async command, not a synchronous Windows callback.
    Ok(WebviewWindowBuilder::from_config(app, config)?
        .always_on_top(always_on_top)
        .build()?)
}

#[cfg(target_os = "windows")]
pub fn show_without_activation(window: &WebviewWindow) -> Result<()> {
    use std::cell::Cell;
    use winsafe::{self as w, co};

    thread_local! {
        static TARGET: Cell<usize> = const { Cell::new(0) };
    }

    extern "system" fn block_activation(code: i32, wparam: usize, lparam: isize) -> isize {
        const HCBT_ACTIVATE: i32 = 5;
        if code == HCBT_ACTIVATE && wparam == TARGET.get() {
            return 1;
        }
        // Forward the original Windows hook code unchanged.
        w::CallNextHookEx(unsafe { co::WH::from_raw(code) }, wparam, lparam)
    }

    struct ActivationGuard {
        hook: w::HHOOK,
        previous: usize,
    }

    impl Drop for ActivationGuard {
        fn drop(&mut self) {
            TARGET.set(self.previous);
            if let Err(err) = self.hook.UnhookWindowsHookEx() {
                log::error!("Failed to remove meter activation hook: {err}");
            }
        }
    }

    // Tao tracks visibility internally. Keep its synchronous show() on the window's
    // owning thread and veto only this HWND's activation for the duration of the call.
    // Borrow Tauri's HWND to check its owner without taking ownership.
    let hwnd = unsafe { w::HWND::from_ptr(window.hwnd()?.0) };
    let thread = w::GetCurrentThreadId();
    anyhow::ensure!(
        hwnd.GetWindowThreadProcessId().0 == thread,
        "Meter must be shown on its UI thread"
    );
    let _guard = ActivationGuard {
        hook: w::HHOOK::SetWindowsHookEx(co::WH::CBT, block_activation, None, Some(thread))?,
        previous: TARGET.replace(hwnd.ptr() as usize),
    };
    window.show()?;
    Ok(())
}
