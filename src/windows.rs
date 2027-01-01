//! Windows backend: UI Automation notification events.
//!
//! A notification carries its text in the event itself, so nothing has to be written into the
//! window first, and it carries a processing mode that screen readers act on. NVDA calls
//! `speech.cancelSpeech()` for `ImportantMostRecent` and `MostRecent` (and, while a say all is
//! running, speaks at `Spri.NOW` instead of cancelling), which is what makes [`Priority::High`]
//! genuinely interrupt here. An MSAA live region cannot do that: its politeness is one setting on
//! the window, not something a single announcement can carry.
//!
//! Raising the event needs a real server-side provider on the window. The provider handed back
//! by `UiaHostProviderFromHwnd` is not one: raising on it returns `S_OK` and reaches no UIA
//! client at all, with no error anywhere. So the window gets subclassed to answer `WM_GETOBJECT`
//! with a provider of our own, which defers to the host provider for everything except being a
//! valid event source.
//!
//! None of this needs the window to be visible. Notifications arrive just the same from a hidden
//! window, which `tests/uia.rs` checks.

// The code `#[implement]` expands to trips these; they are not about anything written here.
#![allow(clippy::ref_as_ptr, clippy::inline_always)]

use std::ffi::c_void;

use windows::{
	Win32::{
		Foundation::{E_NOTIMPL, HWND, LPARAM, LRESULT, WPARAM},
		System::Variant::VARIANT,
		UI::{
			Accessibility::{
				IRawElementProviderSimple, IRawElementProviderSimple_Impl, NotificationKind_Other,
				NotificationProcessing, NotificationProcessing_All, NotificationProcessing_CurrentThenMostRecent,
				NotificationProcessing_ImportantMostRecent, ProviderOptions, ProviderOptions_ServerSideProvider,
				ProviderOptions_UseComThreading, UIA_PATTERN_ID, UIA_PROPERTY_ID, UiaClientsAreListening,
				UiaHostProviderFromHwnd, UiaRaiseNotificationEvent, UiaReturnRawElementProvider, UiaRootObjectId,
			},
			Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
			WindowsAndMessaging::{
				HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WM_GETOBJECT, WM_NCDESTROY,
			},
		},
	},
	core::{BSTR, IUnknown, Interface, Result, implement},
};
use wxdragon::prelude::WxWidget;

use crate::Priority;

/// Windows tells subclasses apart by procedure and ID together, so this only has to differ from
/// other uses of [`subclass_proc`], and there are none.
const SUBCLASS_ID: usize = 0;

/// The minimum a server-side provider can be. It identifies itself, supports no patterns, and
/// defers every property to the HWND host provider, so the window keeps whatever identity
/// wxWidgets already gave it and only gains the ability to raise events.
#[implement(IRawElementProviderSimple)]
struct Provider {
	/// An `HWND`, as a number because COM objects have to be `Send` and a pointer isn't.
	hwnd: isize,
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
	fn ProviderOptions(&self) -> Result<ProviderOptions> {
		Ok(ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0))
	}

	fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
		// The convention is S_OK with a null out pointer, but `IUnknown` is a non-null pointer
		// so the generated shim cannot express that. Reporting the pattern as unimplemented is
		// the honest alternative, and a live region supports no patterns anyway.
		Err(E_NOTIMPL.into())
	}

	fn GetPropertyValue(&self, _property: UIA_PROPERTY_ID) -> Result<VARIANT> {
		// VT_EMPTY makes UIA fall back to the host provider for every property.
		Ok(VARIANT::default())
	}

	fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
		// SAFETY: this takes any window handle, and fails for one that has been destroyed.
		unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as *mut c_void)) }
	}
}

/// The three levels map to genuinely different behaviour rather than collapsing into two, which
/// is why [`Priority::Medium`] uses `CurrentThenMostRecent` rather than `All`.
const fn processing(priority: Priority) -> NotificationProcessing {
	match priority {
		// Queue behind everything already pending, preserving order.
		Priority::Low => NotificationProcessing_All,
		// Let the current utterance finish, then speak this and drop anything staler.
		Priority::Medium => NotificationProcessing_CurrentThenMostRecent,
		// Cut off whatever is being spoken and say this instead.
		Priority::High => NotificationProcessing_ImportantMostRecent,
	}
}

/// Serves the provider, which `ref_data` owns a reference to until the window is destroyed.
unsafe extern "system" fn subclass_proc(
	hwnd: HWND,
	msg: u32,
	wparam: WPARAM,
	lparam: LPARAM,
	_subclass_id: usize,
	ref_data: usize,
) -> LRESULT {
	let data = ref_data as *mut c_void;
	match msg {
		// Only the low 32 bits of `lparam` are the object ID. A 32-bit client may not sign-extend it.
		#[allow(clippy::cast_possible_truncation)]
		WM_GETOBJECT if lparam.0 as i32 == UiaRootObjectId => {
			// SAFETY: `data` is the provider `install` put there, which is only let go of below, as
			// the last message this subclass gets.
			// It is cloned in case the window is destroyed while UI Automation is using it.
			if let Some(provider) = unsafe { IRawElementProviderSimple::from_raw_borrowed(&data) }.cloned() {
				// SAFETY: these are the arguments of the message being handled.
				return unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &provider) };
			}
		}
		WM_NCDESTROY => {
			// SAFETY: the window is still valid during this message, and no provider with both
			// parameters zero is how UI Automation is told to forget what it knows about a window.
			// Removing the subclass means `data` is never read again, so its reference can go.
			unsafe {
				UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None);
				let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
				drop(IRawElementProviderSimple::from_raw(data));
			}
		}
		_ => {}
	}
	// SAFETY: this passes on the message being handled, from inside the subclass procedure.
	unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The provider already installed on `hwnd`, if there is one.
fn installed(hwnd: HWND) -> Option<IRawElementProviderSimple> {
	let mut ref_data = 0;
	// SAFETY: `ref_data` is valid for the write, and this fails for a window without the subclass.
	let found = unsafe { GetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, Some(&raw mut ref_data)) };
	if !found.as_bool() {
		return None;
	}
	let data = ref_data as *mut c_void;
	// SAFETY: a window that has the subclass has a provider in its `ref_data`.
	unsafe { IRawElementProviderSimple::from_raw_borrowed(&data) }.cloned()
}

/// Gives `hwnd` a provider, and the subclass that serves it.
fn install(hwnd: HWND) -> Option<IRawElementProviderSimple> {
	let provider: IRawElementProviderSimple = Provider { hwnd: hwnd.0 as isize }.into();
	let data = provider.clone().into_raw();
	// SAFETY: the procedure has the right signature and lives as long as the program. wxDragon only
	// gives out a handle on the thread that owns the window, which is where this has to happen.
	if unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, data as usize) }.as_bool() {
		Some(provider)
	} else {
		// SAFETY: this is the reference made above, which nothing took over.
		drop(unsafe { IRawElementProviderSimple::from_raw(data) });
		None
	}
}

/// The native handle, or nothing if the window is gone or belongs to another thread.
fn hwnd(window: &impl WxWidget) -> Option<HWND> {
	let hwnd = HWND(window.get_handle());
	(!hwnd.is_invalid()).then_some(hwnd)
}

fn provider(window: &impl WxWidget) -> Option<IRawElementProviderSimple> {
	let hwnd = hwnd(window)?;
	installed(hwnd).or_else(|| install(hwnd))
}

/// Puts `window` ahead of its siblings. A control with no name of its own gets the text of the
/// static control before it, even one that is hidden and empty, which would otherwise leave
/// whatever is created after the live region without a name.
pub fn move_before_siblings(window: &impl WxWidget) {
	if let Some(hwnd) = hwnd(window) {
		// SAFETY: the handle is valid, and this only changes the order of the window's siblings. If it
		// fails the window stays where it was, which doesn't affect announcing.
		let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
	}
}

/// Announcing does this on demand too, but a screen reader that looked at the window before then
/// may remember it as unable to announce.
pub fn prepare(window: &impl WxWidget) -> bool {
	provider(window).is_some()
}

pub fn announce(window: &impl WxWidget, message: &str, priority: Priority) -> bool {
	let Some(provider) = provider(window) else {
		return false;
	};
	// Nothing is listening, so the raise would succeed and reach nobody. Report that honestly
	// rather than claiming the message was delivered.
	// SAFETY: this takes no arguments and can be called at any time.
	if !unsafe { UiaClientsAreListening() }.as_bool() {
		return false;
	}
	let (message, activity) = (BSTR::from(message), BSTR::new());
	// SAFETY: the provider is a server-side one, and the strings outlive the call.
	unsafe {
		UiaRaiseNotificationEvent(&provider, NotificationKind_Other, processing(priority), &message, &activity).is_ok()
	}
}
