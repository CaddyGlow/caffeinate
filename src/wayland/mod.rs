pub mod hotkey;
pub mod inhibitor;

#[allow(unused_imports)]
pub use hotkey::{HotkeyControl, HotkeyListener, spawn_hotkey_listener};
pub use inhibitor::WaylandInhibitor;
