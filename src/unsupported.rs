//! Fallback backend for platforms with no screen reader integration. Every call is a no-op.

// Being `const` would only push `missing_const_for_fn` up into `lib.rs`, whose functions can't be
// `const` on the platforms that call into the system.
#![allow(clippy::missing_const_for_fn)]

use wxdragon::prelude::WxWidget;

use crate::Priority;

pub fn prepare(_window: &impl WxWidget) -> bool {
	false
}

pub fn announce(_window: &impl WxWidget, _message: &str, _priority: Priority) -> bool {
	false
}
