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
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWL_STYLE, GetWindowThreadProcessId, IsWindowVisible, STYLESTRUCT, SW_SHOWNA,
                ShowWindow, WM_STYLECHANGING, WS_VISIBLE,
            },
        },
    };

    unsafe extern "system" fn keep_visible(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if msg == WM_STYLECHANGING && wparam.0 as i32 == GWL_STYLE.0 {
            // WM_STYLECHANGING supplies a writable STYLESTRUCT for this call.
            let style = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
            style.styleNew |= style.styleOld & WS_VISIBLE.0;
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    struct VisibilityGuard(HWND);

    impl Drop for VisibilityGuard {
        fn drop(&mut self) {
            if !unsafe { RemoveWindowSubclass(self.0, Some(keep_visible), 0) }.as_bool() {
                log::error!("Failed to remove meter visibility subclass");
            }
        }
    }

    let hwnd = window.hwnd()?;
    // Subclassing and Tao's synchronous show must run on the HWND's owning thread.
    unsafe {
        anyhow::ensure!(
            GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId(),
            "Meter must be shown on its UI thread"
        );
        // Tao deliberately activates fullscreen windows during its frame refresh.
        // Leave a meter restored in fullscreen for the user to open manually.
        if IsWindowVisible(hwnd).as_bool() || window.is_fullscreen()? {
            return Ok(());
        }

        anyhow::ensure!(
            SetWindowSubclass(hwnd, Some(keep_visible), 0, 0).as_bool(),
            "Failed to install meter visibility subclass"
        );
        let _guard = VisibilityGuard(hwnd);
        // Make the actual visibility transition non-activating. ShowWindow returns
        // the previous visibility, so check the resulting state separately.
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        anyhow::ensure!(IsWindowVisible(hwnd).as_bool(), "Failed to show meter");

        // Sync Tao's visibility flag for later hides. Tao 0.38 clears WS_VISIBLE
        // before SW_SHOW, which would otherwise cause a second, activating show.
        window.show()?;
    }
    Ok(())
}
