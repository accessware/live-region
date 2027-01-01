# live-region

Screen reader announcements for [wxDragon](https://crates.io/crates/wxdragon) applications, on Windows, macOS and Linux.

```rust
use live_region::{LiveRegion, Priority};
use wxdragon::prelude::*;

let panel = Panel::builder(&frame).build();
let live_region = LiveRegion::new(&panel);

live_region.announce("Saved.");
live_region.announce_with_priority("3 new messages.", Priority::Medium);
```

Make one `LiveRegion` for each top-level window and each dialog, along with the window itself. It is a small `Copy` handle, so pass it by value to whatever needs to announce.

## The label

Announcements go through a label in the window. `LiveRegion::new` makes one that is hidden, has no size, and is placed before its siblings, so that it is:

- heard: screen readers get announcements from a hidden label, even in a hidden panel.
- out of the way: it is never shown, focused or laid out, so don't add it to a sizer.
- never mistaken for the name of the control after it. On Windows, any label created just before a text box becomes its name, even one that is hidden and empty.

To announce through a label you already have, such as visible status text, use `LiveRegion::from_label`. It doesn't change the label.

## Announcing

- There is no limit on the length of a message. Whitespace is collapsed, and control characters are removed.
- `announce` interrupts what is being said. Use `announce_with_priority` to wait instead.
- Both return whether the message was handed to the system. On Windows that is false when no screen reader is listening.

## Platforms

- Windows: UI Automation notification events. Low queues behind everything pending, medium lets the current utterance finish before replacing anything older, and high interrupts.
- macOS: accessibility announcement notifications. Priorities are supported, but VoiceOver's implementation is buggy. See the documentation of the `Priority` enum.
- Linux: ATK's `notification` signal, which reaches any AT-SPI screen reader. Low and medium are polite, and high is assertive. ATK before 2.50 gets the older `announcement` signal, which carries no priority.

## Moving from 0.3

The old functions still work, but are deprecated.

| 0.3 | 0.4 |
| --- | --- |
| A `StaticText`, then `set_live_region(&label)` | `LiveRegion::new(&parent)` |
| `set_live_region(&label)` on visible text | `LiveRegion::from_label(label)` |
| `announce(label, text)` | `live_region.announce(text)` |
| `announce_with_priority(label, text, priority)` | `live_region.announce_with_priority(text, priority)` |

Casting a `Priority` to an integer no longer gives its macOS value.
