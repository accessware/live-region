//! Linux backend: ATK's `notification` signal, delivered to screen readers over AT-SPI.

use std::{
	ffi::{CStr, CString, c_char, c_int, c_void},
	ptr::NonNull,
};

use wxdragon::prelude::WxWidget;

use crate::Priority;

// GTK, GObject and ATK are already linked into every wxGTK binary. `build.rs` probes
// `gtk+-3.0` so these resolve without relying on wxdragon-sys's link flags.
unsafe extern "C" {
	fn gtk_widget_get_accessible(widget: *mut c_void) -> *mut c_void;
	/// Returns a `GType`, which is `gsize`.
	safe fn atk_object_get_type() -> usize;
	fn g_signal_lookup(name: *const c_char, itype: usize) -> u32;
	fn g_signal_emit_by_name(instance: *mut c_void, detailed_signal: *const c_char, ...);
}

// `AtkLive`. `ATK_LIVE_NONE` is deliberately absent: we never emit an announcement we
// don't want spoken.
const ATK_LIVE_POLITE: c_int = 1;
const ATK_LIVE_ASSERTIVE: c_int = 2;

const fn politeness(priority: Priority) -> c_int {
	match priority {
		Priority::Low | Priority::Medium => ATK_LIVE_POLITE,
		Priority::High => ATK_LIVE_ASSERTIVE,
	}
}

/// Which announcement signal the running ATK understands.
enum Signal {
	/// `notification`, ATK 2.50 and later. Carries an `AtkLive` politeness with the message.
	Notification,
	/// `announcement`, ATK 2.46 and later. Message only; deprecated in 2.50 by `notification`.
	Announcement,
}

/// An `AtkObject` along with a signal it is known to have.
struct Announcer {
	accessible: NonNull<c_void>,
	signal: Signal,
}

impl Announcer {
	fn of(window: &impl WxWidget) -> Option<Self> {
		let widget = NonNull::new(window.get_handle())?;
		// SAFETY: wxGTK's native handle is the window's `GtkWidget`, and wxDragon returns null
		// instead once the window is gone or when asked from another thread.
		let accessible = NonNull::new(unsafe { gtk_widget_get_accessible(widget.as_ptr()) })?;
		// A class only registers its signals when its first object is made, so this can't be looked
		// up any earlier than here, when there is certain to be one.
		let signal = if has_signal(c"notification") {
			Signal::Notification
		} else if has_signal(c"announcement") {
			Signal::Announcement
		} else {
			return None;
		};
		Some(Self { accessible, signal })
	}
}

fn has_signal(name: &CStr) -> bool {
	// SAFETY: the name is a valid C string, and the type comes from ATK itself.
	unsafe { g_signal_lookup(name.as_ptr(), atk_object_get_type()) != 0 }
}

/// Politeness travels with each announcement, so there is nothing to set up. Reports whether
/// announcing can do anything.
pub fn prepare(window: &impl WxWidget) -> bool {
	Announcer::of(window).is_some()
}

pub fn announce(window: &impl WxWidget, message: &str, priority: Priority) -> bool {
	let Some(Announcer { accessible, signal }) = Announcer::of(window) else {
		return false;
	};
	// The caller has removed control characters, so there is no NUL to fail on.
	let Ok(message) = CString::new(message) else {
		return false;
	};
	// SAFETY: `accessible` is a live `AtkObject` owned by its widget, which outlives this call, and
	// it has the signal. The arguments are what ATK declares for each signal: a string, and for
	// `notification` also an int. ATK copies the string if it needs it for longer.
	unsafe {
		match signal {
			Signal::Notification => g_signal_emit_by_name(
				accessible.as_ptr(),
				c"notification".as_ptr(),
				message.as_ptr(),
				politeness(priority),
			),
			Signal::Announcement => {
				g_signal_emit_by_name(accessible.as_ptr(), c"announcement".as_ptr(), message.as_ptr());
			}
		}
	}
	true
}
