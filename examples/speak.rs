//! Announces something when a button is pressed.

use live_region::LiveRegion;
use wxdragon::prelude::*;

fn main() {
	wxdragon::main(|_app| {
		let frame = Frame::builder().with_title("Live Region Test").with_size(Size { width: 300, height: 200 }).build();

		let panel = Panel::builder(&frame).build();
		let sizer = BoxSizer::builder(Orientation::Vertical).build();

		let button = Button::builder(&panel).with_label("Speak").build();

		let live_region = LiveRegion::new(&panel);

		sizer.add(&button, 0, SizerFlag::All, 10);
		panel.set_sizer(sizer, true);

		button.on_click(move |_| {
			live_region.announce("Hello from the live region!");
		});

		frame.show(true);
	})
	.unwrap();
}
