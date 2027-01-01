//! Links what the Linux backend calls.

use std::env;

use pkg_config::Config;

fn main() {
	println!("cargo::rerun-if-changed=build.rs");
	if env::var_os("CARGO_CFG_TARGET_OS").is_some_and(|os| os == "linux") {
		link_gtk();
	}
}

// The Linux backend calls GTK, GObject and ATK directly. wxdragon-sys already links all
// three, but probe explicitly so we don't silently depend on another crate's build script.
fn link_gtk() {
	if let Err(error) = Config::new().probe("gtk+-3.0") {
		println!("cargo::warning=Could not probe gtk+-3.0 ({error}); relying on wxdragon-sys link flags.");
	}
}
