pub mod hotkey;
pub mod inhibitor;

pub use hotkey::{spawn_hotkey_listener, HotkeyListener};
pub use inhibitor::WaylandInhibitor;
