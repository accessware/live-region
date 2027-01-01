//! Screen reader announcements for [wxDragon](wxdragon) applications.
//!
//! Make one [`LiveRegion`] for each top-level window or dialog, and announce through it whenever
//! something happens that moving the focus would not already tell the user.
//!
//! ```no_run
//! use live_region::{LiveRegion, Priority};
//! use wxdragon::prelude::*;
//!
//! # fn example(frame: &Frame) {
//! let panel = Panel::builder(frame).build();
//! let live_region = LiveRegion::new(&panel);
//! live_region.announce("Saved.");
//! live_region.announce_with_priority("3 new messages.", Priority::Medium);
//! # }
//! ```

#![warn(unused_crate_dependencies)]

use wxdragon::prelude::{Size, StaticText, WxWidget};

#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(not(any(target_os = "windows", target_os = "macos", target_os = "linux")), path = "unsupported.rs")]
mod platform;

/// How insistently a screen reader should deliver an announcement.
///
/// # Windows
///
/// The priority becomes the processing mode of a UI Automation notification. NVDA has been
/// checked to cancel speech for [`High`](Self::High), except during a say all, where it speaks
/// the announcement in between instead of ending the reading. JAWS and Narrator are given the
/// same modes, but how they treat each one has not been tested.
///
/// # Linux
///
/// The priority becomes an `AtkLive` politeness. ATK before 2.50 has no way to pass it on.
///
/// # macOS
///
/// The priority becomes an `NSAccessibilityPriorityLevel`. `VoiceOver`'s queue has significant
/// issues, likely bugs that may change from version to version. Extensive testing suggests that it
/// follows these rules:
///
/// 1. The announcement being spoken is not part of the queue, which only holds future ones.
/// 2. A new announcement with the same priority as the one being spoken interrupts it, and is
///    then added to the queue.
/// 3. A new announcement with high priority interrupts the one being spoken, whatever its priority.
/// 4. The queue is flushed if, and only if, both of them have high priority.
///
/// This has some counterintuitive consequences:
///
/// - High interrupts low (rule 3) and low interrupts low (rule 2), but medium does not interrupt low.
/// - If a low is being spoken and a medium is queued, a new low or high interrupts the low but does
///   not flush the queue (rule 4), so what is heard next is the medium, not the announcement that
///   interrupted.
/// - No combination of priorities guarantees queuing, so a polite and assertive system can't be
///   built on them. Always using high guarantees that nothing is queued. The lower priorities are
///   still useful to wait for what `VoiceOver` says by itself, such as a focus change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Priority {
	/// Waits for everything that is already queued. Polite on Linux.
	Low,
	/// Waits for what is being said, then replaces anything older in the queue. Polite on Linux.
	Medium,
	/// Interrupts what is being said. Assertive on Linux. This is what [`LiveRegion::announce`] uses.
	#[default]
	High,
}

/// Something a window makes screen reader announcements through.
///
/// This is a handle, so copying it is cheap and every copy announces through the same window. It
/// stays safe to use once that window is destroyed.
///
/// Announcements have to be made on the GUI thread. From another thread, go through
/// [`wxdragon::call_after`].
#[derive(Clone, Copy)]
pub struct LiveRegion {
	label: StaticText,
}

impl LiveRegion {
	/// Adds a live region to `parent`, which has to be in the window that is active when it announces.
	///
	/// The label behind it is invisible, is never focused, and doesn't belong in a sizer. It may be
	/// created before or after any other control: it can't be mistaken for the label of one.
	///
	/// Prefer a panel as the parent. wxWidgets stretches the only child of a frame to fill it, and a
	/// live region directly on the frame would count as a second child.
	///
	/// Make this along with the window rather than for the first announcement, which could be lost
	/// while the screen reader is still connecting to it.
	///
	/// # Panics
	///
	/// Panics if `parent` has been destroyed, as making any other control on it would.
	#[must_use]
	pub fn new(parent: &impl WxWidget) -> Self {
		let label = StaticText::builder(parent).with_size(Size::new(0, 0)).build();
		label.show(false);
		#[cfg(target_os = "windows")]
		platform::move_before_siblings(&label);
		Self::from_label(label)
	}

	/// Announces through a label the application already has, such as visible status text.
	///
	/// This never changes what the label says or whether it is shown, and an announcement doesn't
	/// have to match its text.
	#[must_use]
	pub fn from_label(label: StaticText) -> Self {
		// Announcing tries again if this fails, and reports it.
		platform::prepare(&label);
		Self { label }
	}

	/// The label behind this live region, for instance to own a timer that announces later.
	#[must_use]
	pub const fn label(self) -> StaticText {
		self.label
	}

	/// Announces `message` at the default priority, [`Priority::High`].
	///
	/// See [`announce_with_priority`](Self::announce_with_priority) for what is returned.
	#[allow(clippy::must_use_candidate, reason = "most announcements have nothing to fall back to")]
	pub fn announce(self, message: &str) -> bool {
		self.announce_with_priority(message, Priority::default())
	}

	/// Announces `message` at `priority`.
	///
	/// Whitespace is collapsed and control characters are removed, since screen readers may read
	/// them out. There is no limit on the length.
	///
	/// Returns whether the message was handed to the system, which doesn't promise that it was
	/// spoken. It is false if nothing but whitespace was left of the message, if the system has no
	/// support for announcements, and, on Windows and Linux, if the window has been destroyed. On
	/// Windows it is also false if nothing is listening, so an application can speak in another way.
	///
	/// On macOS the message is sent on the next iteration of the main run loop, so that what the
	/// calling event handler goes on to do, such as moving the caret, doesn't drown it out.
	#[allow(clippy::must_use_candidate, reason = "most announcements have nothing to fall back to")]
	pub fn announce_with_priority(self, message: &str, priority: Priority) -> bool {
		let message = clean(message);
		!message.is_empty() && platform::announce(&self.label, &message, priority)
	}
}

/// Removes control characters, and turns each run of whitespace into a single space.
fn clean(message: &str) -> String {
	let mut cleaned = String::with_capacity(message.len());
	for word in message.split_whitespace() {
		let before = cleaned.len();
		if before > 0 {
			cleaned.push(' ');
		}
		let start = cleaned.len();
		cleaned.extend(word.chars().filter(|ch| !ch.is_control()));
		if cleaned.len() == start {
			cleaned.truncate(before);
		}
	}
	cleaned
}

/// Prepares `window` to be announced through.
#[deprecated(since = "0.4.0", note = "use `LiveRegion::new`, or `LiveRegion::from_label` to keep your own label")]
#[allow(clippy::must_use_candidate)]
pub fn set_live_region(window: &impl WxWidget) -> bool {
	platform::prepare(window)
}

/// Announces `message` at [`Priority::High`].
#[deprecated(since = "0.4.0", note = "use `LiveRegion::announce`")]
pub fn announce(label: StaticText, message: &str) {
	LiveRegion { label }.announce(message);
}

/// Announces `message` at `priority`.
#[deprecated(since = "0.4.0", note = "use `LiveRegion::announce_with_priority`")]
pub fn announce_with_priority(label: StaticText, message: &str, priority: Priority) {
	LiveRegion { label }.announce_with_priority(message, priority);
}

#[cfg(test)]
mod tests {
	use super::{Priority, clean};

	#[test]
	fn whitespace_is_collapsed_and_trimmed() {
		assert_eq!(clean("  one\r\n\ttwo   three \n"), "one two three");
	}

	#[test]
	fn a_page_or_line_separator_still_separates_words() {
		assert_eq!(clean("one\u{c}two\u{b}three\u{85}four\u{2028}five"), "one two three four five");
	}

	#[test]
	fn control_characters_are_removed() {
		assert_eq!(clean("a\0b \u{1b}\u{7} c"), "ab c");
	}

	#[test]
	fn nothing_to_say_is_empty() {
		assert_eq!(clean(""), "");
		assert_eq!(clean(" \n\0 \u{7}"), "");
	}

	#[test]
	fn a_long_message_is_kept_whole() {
		let message = "नमस्ते world ".repeat(10_000);
		assert_eq!(clean(&message), message.trim_end());
	}

	#[test]
	fn the_default_priority_interrupts() {
		assert_eq!(Priority::default(), Priority::High);
	}
}
