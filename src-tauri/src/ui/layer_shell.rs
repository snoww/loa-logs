//! Optional Wayland overlay mode for the mini meter: a wlr-layer-shell surface (via
//! gtk-layer-shell, loaded at runtime so it stays optional) is drawn above fullscreen windows
//! and never takes focus. The compositor places layer surfaces and resizing one can freeze
//! GTK3's drawing, so the surface covers the whole output, the frontend draws the meter at
//! `miniOverlayGeometry`, and only the input region changes.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[cfg(target_os = "linux")]
pub use imp::{OverlayGeometry, init_mini_overlay, set_input_region};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Window-state key of the overlay, excluded in main.rs: its full-output size must neither
/// overwrite nor be restored from the normal mini window's saved state.
pub const OVERLAY_STATE_LABEL: &str = "mini-overlay";

pub fn is_active() -> bool {
    ACTIVE.load(Relaxed)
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

    use super::{ACTIVE, Relaxed};
    use crate::constants::METER_MINI_WINDOW_LABEL;

    /// Meter box inside the overlay, in logical pixels.
    #[derive(serde::Deserialize)]
    pub struct OverlayGeometry {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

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

    fn is_supported(lib: &Library) -> bool {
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

    pub fn init_mini_overlay(window: tauri::Window) {
        if window.label() != METER_MINI_WINDOW_LABEL {
            return;
        }
        let Some(lib) = library().filter(|lib| is_supported(lib)) else {
            return;
        };
        let Ok(window) = window.gtk_window() else {
            return;
        };
        if window.is_realized() {
            warn!("layer-shell: mini window already realized, cannot become an overlay");
            return;
        }
        // SAFETY: on_window_ready runs on the GTK main thread, with a valid unrealized GtkWindow.
        let result =
            unsafe { init_layer_shell(lib, window.upcast_ref::<gtk::Window>().to_glib_none().0) };
        if let Err(err) = result {
            warn!("layer-shell: {err}");
            return;
        }
        set_input_region(&window, None);
        ACTIVE.store(true, Relaxed);
        info!("mini meter running as wayland layer-shell overlay");
    }

    unsafe fn init_layer_shell(lib: &Library, w: Win) -> Result<(), libloading::Error> {
        unsafe {
            let init_for_window: Symbol<unsafe extern "C" fn(Win)> =
                lib.get(b"gtk_layer_init_for_window\0")?;
            let set_namespace: Symbol<unsafe extern "C" fn(Win, *const c_char)> =
                lib.get(b"gtk_layer_set_namespace\0")?;
            let set_layer: Symbol<unsafe extern "C" fn(Win, c_int)> =
                lib.get(b"gtk_layer_set_layer\0")?;
            let set_exclusive_zone: Symbol<unsafe extern "C" fn(Win, c_int)> =
                lib.get(b"gtk_layer_set_exclusive_zone\0")?;
            let set_anchor: Symbol<unsafe extern "C" fn(Win, c_int, c_int)> =
                lib.get(b"gtk_layer_set_anchor\0")?;

            init_for_window(w);
            set_namespace(w, c"loa-logs-mini".as_ptr());
            set_layer(w, 3); // GTK_LAYER_SHELL_LAYER_OVERLAY: above fullscreen windows
            // Keep the default GTK_LAYER_SHELL_KEYBOARD_MODE_NONE so the game retains focus.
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
