//! Checks what a screen reader gets on Windows, by being a UI Automation client.
//!
//! The client has to be in another process than the window, as a screen reader is: in the same one,
//! UI Automation delivers every notification twice. So this runs itself again to make the window.

#[cfg(windows)]
use std::env;

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
	if env::args().any(|arg| arg == windows_test::APP) {
		windows_test::app();
	} else {
		windows_test::client();
	}
}

#[cfg(windows)]
#[allow(
	clippy::undocumented_unsafe_blocks,
	reason = "plain calls into COM, with nothing to uphold but valid arguments"
)]
#[allow(clippy::ref_as_ptr, clippy::inline_always, reason = "`#[implement]` expands to code that trips these")]
mod windows_test {
	use std::{
		cell::Cell,
		env,
		io::{BufRead, BufReader},
		process::{self, Child, Command, Stdio},
		sync::mpsc::{Sender, channel},
		time::Duration,
	};

	use live_region::{LiveRegion, Priority};
	use windows::{
		Win32::{
			Foundation::HWND,
			System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
			UI::{
				Accessibility::{
					CUIAutomation8, IUIAutomation5, IUIAutomationElement, IUIAutomationNotificationEventHandler,
					IUIAutomationNotificationEventHandler_Impl, NotificationKind, NotificationProcessing,
					NotificationProcessing_All, NotificationProcessing_CurrentThenMostRecent,
					NotificationProcessing_ImportantMostRecent, TreeScope_Subtree,
				},
				WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow},
			},
		},
		core::{BSTR, Ref, Result, implement},
	};
	use wxdragon::{prelude::*, timer::Timer};

	pub const APP: &str = "--app";
	const LONG: usize = 100_000;
	const TIMEOUT: Duration = Duration::from_secs(20);

	#[derive(Debug, PartialEq, Eq)]
	struct Heard {
		message: String,
		processing: NotificationProcessing,
	}

	#[implement(IUIAutomationNotificationEventHandler)]
	struct Handler(Sender<(i32, Heard)>);

	impl IUIAutomationNotificationEventHandler_Impl for Handler_Impl {
		fn HandleNotificationEvent(
			&self,
			sender: Ref<IUIAutomationElement>,
			_kind: NotificationKind,
			processing: NotificationProcessing,
			message: &BSTR,
			_activity: &BSTR,
		) -> Result<()> {
			let process = unsafe { sender.ok()?.CurrentProcessId()? };
			// The test may have failed and stopped listening already.
			let _ = self.0.send((process, Heard { message: String::from_utf16_lossy(message), processing }));
			Ok(())
		}
	}

	/// Ends the application however the test ends.
	struct App(Child);

	impl Drop for App {
		fn drop(&mut self) {
			let _ = self.0.kill();
			let _ = self.0.wait();
		}
	}

	/// Listens the way NVDA does, for notifications from anywhere on the desktop.
	pub fn client() {
		let (sender, receiver) = channel();
		let handler: IUIAutomationNotificationEventHandler = Handler(sender).into();
		let automation: IUIAutomation5 = unsafe {
			CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
			CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap()
		};
		unsafe {
			let desktop = automation.GetRootElement().unwrap();
			automation.AddNotificationEventHandler(&desktop, TreeScope_Subtree, None, &handler).unwrap();
		}

		let mut app = App(Command::new(env::current_exe().unwrap()).arg(APP).stdout(Stdio::piped()).spawn().unwrap());
		let process = i32::try_from(app.0.id()).unwrap();
		let mut lines = BufReader::new(app.0.stdout.take().unwrap()).lines();
		let mut read = |name: &str| {
			let line = lines.next().expect("the application ended early").unwrap();
			line.strip_prefix(name).unwrap_or_else(|| panic!("expected {name}, got {line}")).to_owned()
		};

		let text_box: isize = read("text box: ").parse().unwrap();
		assert_eq!(read("results: "), "[true, true, true, true, true, true]");
		assert_eq!(read("nothing to say: "), "false");
		assert_eq!(read("destroyed: "), "false");

		let mut heard = Vec::new();
		loop {
			let (from, notification) = receiver.recv_timeout(TIMEOUT).expect("an announcement never arrived");
			if from != process {
				continue;
			}
			if notification.message == "end" {
				break;
			}
			heard.push(notification);
		}
		let expected = [
			("low".to_owned(), NotificationProcessing_All),
			("medium".to_owned(), NotificationProcessing_CurrentThenMostRecent),
			("high".to_owned(), NotificationProcessing_ImportantMostRecent),
			("x".repeat(LONG), NotificationProcessing_ImportantMostRecent),
			("through status text".to_owned(), NotificationProcessing_ImportantMostRecent),
			("in a hidden panel".to_owned(), NotificationProcessing_ImportantMostRecent),
		]
		.map(|(message, processing)| Heard { message, processing });
		assert!(heard == expected, "heard {:?}", heard.iter().map(summary).collect::<Vec<_>>());

		let name = unsafe { automation.ElementFromHandle(HWND(text_box as *mut _)).unwrap().CurrentName().unwrap() };
		assert_eq!(String::from_utf16_lossy(&name), "Name", "the live region took the text box's name");
		println!("every announcement arrived once, and the text box kept its name");
	}

	fn summary(heard: &Heard) -> (String, usize, i32) {
		(heard.message.chars().take(30).collect(), heard.message.len(), heard.processing.0)
	}

	pub fn app() {
		wxdragon::main(|_| {
			let frame = Frame::builder().with_title("live-region test").with_size(Size::new(300, 200)).build();
			let panel = Panel::builder(&frame).build();
			StaticText::builder(&panel).with_label("Name").build();
			// Between a text box and its label, where it would do the most harm.
			let live_region = LiveRegion::new(&panel);
			let text_box = TextCtrl::builder(&panel).build();
			let status = LiveRegion::from_label(StaticText::builder(&panel).with_label("Ready").build());
			let hidden_panel = Panel::builder(&panel).build();
			hidden_panel.show(false);
			let hidden = LiveRegion::new(&hidden_panel);
			let doomed = LiveRegion::new(&panel);
			doomed.label().destroy();
			// Shown without taking the focus from whoever is running this.
			let _ = unsafe { ShowWindow(HWND(frame.get_handle()), SW_SHOWNOACTIVATE) };
			println!("text box: {}", text_box.get_handle() as isize);

			let ticks = Cell::new(0);
			let timer = Box::leak(Box::new(Timer::new(&frame)));
			timer.on_tick(move |_| {
				ticks.set(ticks.get() + 1);
				match ticks.get() {
					1 => {
						let results = [
							live_region.announce_with_priority("low", Priority::Low),
							live_region.announce_with_priority("medium", Priority::Medium),
							live_region.announce(" high\r\n"),
							live_region.announce(&"x".repeat(LONG)),
							status.announce("through status text"),
							hidden.announce("in a hidden panel"),
						];
						println!("results: {results:?}");
						println!("nothing to say: {}", live_region.announce(" \n"));
						println!("destroyed: {}", doomed.announce("from beyond"));
						live_region.announce("end");
					}
					// Only if the client ended without ending this.
					120 => process::exit(1),
					_ => {}
				}
			});
			timer.start(500, false);
		})
		.unwrap();
	}
}
