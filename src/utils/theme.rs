use std::env;
use std::fs;

pub fn detect_dark_theme() -> bool {
    // Check GTK theme first
    if let Ok(theme) = env::var("GTK_THEME") {
        return theme.to_lowercase().contains("dark");
    }

    // Check gsettings for GNOME
    if let Ok(output) = std::process::Command::new("gsettings")
        .args(&["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
    {
        let theme = String::from_utf8_lossy(&output.stdout).to_lowercase();
        if theme.contains("dark") {
            return true;
        }
    }

    // Check KDE theme
    if let Ok(contents) =
        fs::read_to_string(dirs::config_dir().unwrap_or_default().join("kdeglobals"))
    {
        if contents.contains("LookAndFeelPackage=org.kde.breezedark") {
            return true;
        }
    }

    // Default to dark for most Wayland compositors
    true
}
