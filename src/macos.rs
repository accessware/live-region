//! macOS backend: announcement requests posted to `VoiceOver`.

use dispatch2::DispatchQueue;
use objc2::{MainThreadMarker, runtime::AnyObject};
use objc2_app_kit::{
	NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
	NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel,
	NSApplication,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use wxdragon::prelude::WxWidget;

use crate::Priority;

const fn level(priority: Priority) -> NSAccessibilityPriorityLevel {
	match priority {
		Priority::Low => NSAccessibilityPriorityLevel::Low,
		Priority::Medium => NSAccessibilityPriorityLevel::Medium,
		Priority::High => NSAccessibilityPriorityLevel::High,
	}
}

/// Announcements come from the application rather than a window, so there is nothing to prepare.
// Being `const` would only push `missing_const_for_fn` up into `lib.rs`, whose functions can't be
// `const` on the platforms that call into the system.
#[allow(clippy::missing_const_for_fn)]
pub fn prepare(_window: &impl WxWidget) -> bool {
	true
}

/// Posts the announcement on the next iteration of the main run loop. Posted straight away, it
/// races with what `VoiceOver` says about the rest of this iteration, such as a caret move right
/// after announcing.
///
/// There is still a race somewhere in `VoiceOver`, so this works about 90% of the time. No approach
/// tried so far is completely reliable.
pub fn announce(_window: &impl WxWidget, message: &str, priority: Priority) -> bool {
	let message = message.to_owned();
	DispatchQueue::main().exec_async(move || post(&message, priority));
	true
}

fn post(message: &str, priority: Priority) {
	// The main queue only ever runs on the main thread.
	let Some(main_thread) = MainThreadMarker::new() else {
		return;
	};
	let app = NSApplication::sharedApplication(main_thread);
	let message = NSString::from_str(message);
	let priority = NSNumber::new_isize(level(priority).0);
	// SAFETY: AppKit initializes these constants before any code of ours runs, and never changes them.
	let (notification, message_key, priority_key) = unsafe {
		(NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey)
	};
	let values: [&AnyObject; 2] = [&message, &priority];
	let info = NSDictionary::from_slices(&[message_key, priority_key], &values);
	// SAFETY: the application is an accessibility element, and each key has the type of value that
	// AppKit documents for it: a string for the announcement and a number for the priority.
	unsafe { NSAccessibilityPostNotificationWithUserInfo(&app, notification, Some(&info)) };
}
