use clap::{Parser, Subcommand};
use anyhow::Context;

mod config;
mod wayland;
mod minimal_tray;
mod tray;
mod error;
mod utils;

use config::AppConfig;
use minimal_tray::MinimalTray;
use tray::SystemTray;

#[derive(Parser)]
#[command(name = "caffeinate")]
#[command(about = "A Wayland idle inhibitor with system tray")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Force dark theme
    #[arg(long)]
    dark: bool,

    /// Force light theme  
    #[arg(long)]
    light: bool,

    /// Use pixmap icons instead of nerd fonts
    #[arg(long)]
    use_pixmap: bool,

    /// Active icon (overrides config)
    #[arg(long)]
    icon_active: Option<String>,

    /// Inactive icon (overrides config)
    #[arg(long)]
    icon_inactive: Option<String>,

    /// Auto-disable timeout in minutes (0 = no timeout)
    #[arg(long)]
    timeout: Option<u64>,

    /// Verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Run without system tray (background mode only)
    #[arg(long)]
    no_tray: bool,

    /// Use minimal tray implementation (default: full-featured tray)
    #[arg(long)]
    minimal_tray: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate default config file
    InitConfig,
    /// Show current config
    ShowConfig,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Initialize logging
    let log_level = if cli.verbose { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(log_level))
        .init();

    match cli.command {
        Some(Commands::InitConfig) => {
            let config = AppConfig::default();
            config.save().context("Failed to save config")?;
            println!("Default config created at ~/.config/caffeinate/config.toml");
            return Ok(());
        }
        Some(Commands::ShowConfig) => {
            let config = AppConfig::load().context("Failed to load config")?;
            println!("{:#?}", config);
            return Ok(());
        }
        None => {}
    }

    let mut config = AppConfig::load().context("Failed to load configuration")?;
    
    // Apply CLI overrides
    apply_cli_overrides(&mut config, &cli);

    log::info!("Starting Caffeinate...");

    if cli.no_tray {
        // Run in background mode only
        log::info!("Running in background mode (no system tray)");
        let mut wayland_inhibitor = crate::wayland::WaylandInhibitor::new()
            .context("Failed to initialize Wayland inhibitor")?;

        if let Ok(state) = wayland_inhibitor.toggle_inhibitor() {
            log::info!("Wayland idle inhibitor is now {}", if state { "ACTIVE" } else { "INACTIVE" });
            log::info!("Use Ctrl+C or 'pkill caffeinate' to stop.");
        } else {
            log::error!("Failed to activate Wayland idle inhibitor");
            return Err(anyhow::anyhow!("Failed to activate idle inhibitor"));
        }
    } else if cli.minimal_tray {
        // Use minimal tray implementation
        log::info!("Using minimal tray implementation");
        match MinimalTray::new(config.clone()) {
            Ok(tray) => {
                log::info!("Caffeinate minimal tray created. Click to toggle.");
                tray.spawn_tray().map_err(|e| anyhow::anyhow!("Tray error: {}", e))?;
            }
            Err(e) => {
                log::error!("Failed to create minimal tray: {}", e);
                return Err(anyhow::anyhow!("Failed to create tray"));
            }
        }
    } else {
        // Use full-featured SystemTray
        log::info!("Using full-featured system tray");
        match SystemTray::new(config.clone()) {
            Ok(tray) => {
                log::info!("Caffeinate system tray created. Click to toggle.");
                tray.spawn_tray().map_err(|e| anyhow::anyhow!("Tray error: {}", e))?;
            }
            Err(e) => {
                log::warn!("Failed to create system tray ({}), falling back to background mode", e);

                // Fallback to background mode
                let mut wayland_inhibitor = crate::wayland::WaylandInhibitor::new()
                    .context("Failed to initialize Wayland inhibitor")?;

                if let Ok(state) = wayland_inhibitor.toggle_inhibitor() {
                    log::info!("Wayland idle inhibitor is now {}", if state { "ACTIVE" } else { "INACTIVE" });
                    log::info!("Caffeinate is running in background mode. Use Ctrl+C or 'pkill caffeinate' to stop.");
                } else {
                    log::error!("Failed to activate Wayland idle inhibitor");
                    return Err(anyhow::anyhow!("Failed to activate idle inhibitor"));
                }
            }
        }
    }

    // Graceful shutdown
    ctrlc::set_handler(move || {
        log::info!("Shutting down Caffeinate...");
        std::process::exit(0);
    }).expect("Error setting Ctrl-C handler");

    // Run forever
    loop {
        std::thread::park();
    }
}

fn apply_cli_overrides(config: &mut AppConfig, cli: &Cli) {
    if cli.dark {
        config.theme.force_dark = true;
        config.theme.auto_detect = false;
    }
    if cli.light {
        config.theme.force_dark = false;
        config.theme.auto_detect = false;
    }
    if cli.use_pixmap {
        config.icons.use_nerd_font = false;
    }
    if let Some(ref icon) = cli.icon_active {
        config.icons.active = icon.clone();
    }
    if let Some(ref icon) = cli.icon_inactive {
        config.icons.inactive = icon.clone();
    }
    if let Some(timeout) = cli.timeout {
        config.behavior.auto_disable_timeout = timeout;
    }
}
