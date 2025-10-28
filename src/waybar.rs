/// Waybar module implementation for Caffeinate
///
/// This module outputs JSON format for Waybar custom modules and listens
/// for D-Bus signals to provide real-time status updates.
///
/// Usage in Waybar config:
/// ```json
/// "custom/caffeinate": {
///     "exec": "caffeinate-waybar",
///     "return-type": "json",
///     "interval": "once",
///     "on-click": "caffeinate-waybar toggle",
///     "on-click-right": "caffeinate cli disable",
///     "on-click-middle": "caffeinate-waybar timeout"
/// }
/// ```
use crate::client::dbus_client::DbusClient;
use crate::config::AppConfig;
use crate::error::Result;
use futures_util::StreamExt;
use serde::Serialize;
use std::env;

/// JSON output format for Waybar
#[derive(Debug, Serialize)]
struct WaybarOutput {
    text: String,
    tooltip: String,
    class: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    alt: Option<String>,
}

impl WaybarOutput {
    fn new(text: String, tooltip: String, class: String) -> Self {
        Self {
            text,
            tooltip,
            class,
            alt: None,
        }
    }

    fn with_alt(mut self, alt: String) -> Self {
        self.alt = Some(alt);
        self
    }

    fn print(&self) {
        if let Ok(json) = serde_json::to_string(self) {
            println!("{}", json);
        }
    }
}

/// Main entry point for the Waybar module
pub async fn run() -> Result<()> {
    // Check if this is a click action
    let args: Vec<String> = env::args().collect();
    if args.len() > 1 {
        return handle_action(&args[1]).await;
    }

    // Load config for icon settings
    let config = AppConfig::load().unwrap_or_default();

    // Connect to daemon
    let client = match DbusClient::connect().await {
        Ok(client) => client,
        Err(_) => {
            // Daemon not running
            print_error(&config);
            return Ok(());
        }
    };

    // Get initial status
    if let Ok(status) = client.get_status().await {
        print_status(&config, status.active, status.timeout);
    }

    // Subscribe to state changes
    let proxy = client.proxy();
    let mut state_stream = proxy.receive_state_changed().await?;

    // Listen for state changes
    while let Some(signal) = state_stream.next().await {
        if let Ok(args) = signal.args() {
            let active = args.active;
            // Fetch full status to get timeout info
            if let Ok(status) = client.get_status().await {
                print_status(&config, active, status.timeout);
            }
        }
    }

    Ok(())
}

/// Handle click actions
async fn handle_action(action: &str) -> Result<()> {
    let client = DbusClient::connect().await?;

    match action {
        "toggle" => {
            client.toggle().await?;
        }
        "enable" => {
            client.enable().await?;
        }
        "disable" => {
            client.disable().await?;
        }
        "timeout" => {
            // Prompt for timeout using zenity/kdialog
            if let Some(minutes) = prompt_timeout().await {
                client.set_timeout(minutes).await?;
            }
        }
        _ => {
            eprintln!("Unknown action: {}", action);
        }
    }

    Ok(())
}

/// Print status in Waybar JSON format
fn print_status(config: &AppConfig, active: bool, timeout: u64) {
    let icon_def = if active {
        &config.icons.active
    } else {
        &config.icons.inactive
    };

    // Extract icon text for waybar - use value for font source, or fallback
    let icon_text = icon_def.value.clone().unwrap_or_else(|| {
        // Fallback to default icons if no value specified
        if active {
            "☕".to_string()
        } else {
            "💤".to_string()
        }
    });

    let class = if active { "active" } else { "inactive" };

    let tooltip = if active {
        if timeout > 0 {
            format!("Caffeinate: Active (auto-disable in {} min)", timeout)
        } else {
            "Caffeinate: Active".to_string()
        }
    } else {
        "Caffeinate: Inactive".to_string()
    };

    let output = WaybarOutput::new(icon_text, tooltip, class.to_string())
        .with_alt(if active { "active" } else { "inactive" }.to_string());

    output.print();
}

/// Print error state
fn print_error(config: &AppConfig) {
    // Extract icon text for error state - use inactive icon value or fallback
    let icon_text = config.icons.inactive.value.clone().unwrap_or_else(|| "💤".to_string());

    let output = WaybarOutput::new(
        icon_text,
        "Caffeinate: Daemon not running".to_string(),
        "error".to_string(),
    )
    .with_alt("error".to_string());

    output.print();
}

/// Prompt user for timeout using zenity or kdialog
async fn prompt_timeout() -> Option<u64> {
    // Try zenity first
    if let Ok(output) = tokio::process::Command::new("zenity")
        .args([
            "--entry",
            "--title=Caffeinate Timeout",
            "--text=Enter auto-disable timeout in minutes (0 to disable):",
            "--entry-text=30",
        ])
        .output()
        .await
    {
        if output.status.success() {
            let input = String::from_utf8_lossy(&output.stdout);
            if let Ok(minutes) = input.trim().parse::<u64>() {
                return Some(minutes);
            }
        }
    }

    // Try kdialog as fallback
    if let Ok(output) = tokio::process::Command::new("kdialog")
        .args([
            "--inputbox",
            "Enter auto-disable timeout in minutes (0 to disable):",
            "30",
            "--title",
            "Caffeinate Timeout",
        ])
        .output()
        .await
    {
        if output.status.success() {
            let input = String::from_utf8_lossy(&output.stdout);
            if let Ok(minutes) = input.trim().parse::<u64>() {
                return Some(minutes);
            }
        }
    }

    None
}
