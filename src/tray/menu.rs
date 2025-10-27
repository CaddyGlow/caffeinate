/// Shared helpers for tray menu construction.
pub const PRESET_TIMEOUTS: &[u64] = &[0, 15, 30, 60, 120, 240];

/// Human-readable label for a preset timeout option.
pub fn preset_label(minutes: u64) -> String {
    if minutes == 0 {
        "No timeout".into()
    } else {
        format!("{minutes} minutes")
    }
}

/// Summary line showing the currently active timeout.
pub fn timeout_summary(minutes: u64) -> String {
    if minutes == 0 {
        "Timeout: None".into()
    } else {
        format!("Timeout: {minutes} min")
    }
}
