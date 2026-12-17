//! Optional Wayland overlay mode for the mini meter: a wlr-layer-shell surface (via
//! gtk-layer-shell, loaded at runtime so it stays optional) is drawn above fullscreen windows
//! and never takes focus. The compositor places layer surfaces and resizing one can freeze
//! GTK3's drawing, so the surface covers the whole output, the frontend draws the meter at
//! `miniOverlayGeometry`, and only the input region changes.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde::Deserialize;
use tauri::{AppHandle, WebviewWindow};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Window-state key of the overlay, excluded in main.rs: its full-output size must neither
/// overwrite nor be restored from the normal mini window's saved state.
pub const OVERLAY_STATE_LABEL: &str = "mini-overlay";

/// Meter box inside the overlay, in logical pixels.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct OverlayGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn is_active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Checks whether the mini window can become an overlay. Call before building it: the
/// window-state plugin reads `is_active` when the window is created.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn activate(app: &AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    ACTIVE.store(on_main_thread(app, imp::is_supported), Relaxed);
    is_active()
}

/// Turns the mini window into an overlay. Call right after building it, before it's shown.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn init_mini_overlay(window: &WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        let window_ = window.clone();
        let ok = on_main_thread(tauri::Manager::app_handle(window), move || {
            window_.gtk_window().is_ok_and(|w| imp::init(&w))
        });
        ACTIVE.store(ok, Relaxed);
    }
}

/// Edit mode: only the meter box takes input. Otherwise everything clicks through.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn configure_mini_overlay(
    window: &WebviewWindow,
    edit: bool,
    geometry: OverlayGeometry,
) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    if is_active() {
        let window_ = window.clone();
        return window.run_on_main_thread(move || {
            if let Ok(w) = window_.gtk_window() {
                imp::set_input_region(&w, edit.then_some(geometry));
            }
        });
    }
    Ok(())
}

/// Runs `f` on the GTK main thread (inline if already there) and waits for its result.
#[cfg(target_os = "linux")]
fn on_main_thread(app: &AppHandle, f: impl FnOnce() -> bool + Send + 'static) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .is_ok()
        && rx.recv().unwrap_or(false)
}

#[cfg(target_os = "linux")]
mod imp {
    use std::ffi::{c_char, c_int};
    use std::sync::OnceLock;

    use gtk::cairo::{RectangleInt, Region};
    use gtk::glib::translate::ToGlibPtr;
    use gtk::prelude::*;
    use libloading::{Library, Symbol};
    use log::*;

    use super::OverlayGeometry;

    type Win = *mut gtk::ffi::GtkWindow;

    /// Loaded once and never unloaded: GTK calls into it for the window's lifetime.
    fn library() -> Option<&'static Library> {
        static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
        LIBRARY
            .get_or_init(|| {
                unsafe { Library::new("libgtk-layer-shell.so.0") }
                    .inspect_err(|err| {
                        info!("layer-shell: libgtk-layer-shell not available: {err}")
                    })
                    .ok()
            })
            .as_ref()
    }

    pub fn is_supported() -> bool {
        let Some(lib) = library() else {
            return false;
        };
        // SAFETY: called on the GTK main thread
        let supported = unsafe {
            lib.get::<unsafe extern "C" fn() -> c_int>(b"gtk_layer_is_supported\0")
                .is_ok_and(|is_supported| is_supported() != 0)
        };
        if !supported {
            info!("layer-shell: not supported by this session (X11, GNOME, ...)");
        }
        supported
    }

    pub fn init(window: &gtk::ApplicationWindow) -> bool {
        if window.is_realized() {
            warn!("layer-shell: mini window already realized, cannot become an overlay");
            return false;
        }
        let Some(lib) = library() else {
            return false;
        };
        // SAFETY: GTK main thread, valid unrealized GtkWindow
        let result =
            unsafe { init_layer_shell(lib, window.upcast_ref::<gtk::Window>().to_glib_none().0) };
        if let Err(err) = result {
            warn!("layer-shell: {err}");
            return false;
        }
        info!("mini meter running as wayland layer-shell overlay");
        set_input_region(window, None);
        true
    }

    unsafe fn init_layer_shell(lib: &Library, w: Win) -> Result<(), libloading::Error> {
        unsafe {
            let init_for_window: Symbol<unsafe extern "C" fn(Win)> =
                lib.get(b"gtk_layer_init_for_window\0")?;
            let set_namespace: Symbol<unsafe extern "C" fn(Win, *const c_char)> =
                lib.get(b"gtk_layer_set_namespace\0")?;
            let set_layer: Symbol<unsafe extern "C" fn(Win, c_int)> =
                lib.get(b"gtk_layer_set_layer\0")?;
            let set_keyboard_mode: Symbol<unsafe extern "C" fn(Win, c_int)> =
                lib.get(b"gtk_layer_set_keyboard_mode\0")?;
            let set_exclusive_zone: Symbol<unsafe extern "C" fn(Win, c_int)> =
                lib.get(b"gtk_layer_set_exclusive_zone\0")?;
            let set_anchor: Symbol<unsafe extern "C" fn(Win, c_int, c_int)> =
                lib.get(b"gtk_layer_set_anchor\0")?;

            init_for_window(w);
            set_namespace(w, c"loa-logs-mini".as_ptr());
            set_layer(w, 3); // GTK_LAYER_SHELL_LAYER_OVERLAY: above fullscreen windows
            set_keyboard_mode(w, 0); // GTK_LAYER_SHELL_KEYBOARD_MODE_NONE: never focused
            set_exclusive_zone(w, -1); // cover panels too
            for edge in 0..4 {
                set_anchor(w, edge, 1); // left, right, top, bottom: the whole output
            }
            Ok(())
        }
    }

    /// `None` = no input anywhere. GDK only sends the region with the next frame, hence the redraw.
    pub fn set_input_region(window: &gtk::ApplicationWindow, rect: Option<OverlayGeometry>) {
        let region = match rect {
            Some(r) => Region::create_rectangle(&RectangleInt::new(
                r.x.round() as i32,
                r.y.round() as i32,
                r.width.round() as i32,
                r.height.round() as i32,
            )),
            None => Region::create(),
        };
        window.input_shape_combine_region(Some(&region));
        window.queue_draw();
    }
}
