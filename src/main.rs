use clap::{Parser, Subcommand};
use anyhow::Context;

mod config;
mod wayland;
mod minimal_tray;
mod tray;
mod error;
mod utils;
mod protocol;
mod daemon;
mod client;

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
    /// Run as daemon (background service)
    Daemon,
    /// Run system tray client (connects to daemon)
    Tray,
    /// CLI commands to control the daemon
    #[command(subcommand)]
    Cli(client::cli::CliCommand),
    /// Run in standalone mode (monolithic, no daemon)
    Standalone,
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
        Some(Commands::Daemon) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate daemon...");

            // Run daemon with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            return runtime.block_on(async {
                daemon::run_daemon(config)
                    .await
                    .context("Daemon failed")
            });
        }
        Some(Commands::Tray) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate tray client...");

            // Run tray with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            return runtime.block_on(async {
                match client::tray_client::TrayClient::new(config).await {
                    Ok(tray) => {
                        log::info!("Caffeinate tray client created. Click to toggle.");
                        tray.run().await.context("Tray error")
                    }
                    Err(e) => {
                        log::error!("Failed to create tray client: {}", e);
                        Err(anyhow::anyhow!("Failed to create tray"))
                    }
                }
            });
        }
        Some(Commands::Cli(cli_cmd)) => {
            // Run CLI command
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            return runtime.block_on(async {
                client::cli::run_cli(cli_cmd)
                    .await
                    .context("CLI command failed")
            });
        }
        Some(Commands::Standalone) => {
            // Run in standalone mode (backward compatibility)
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate in standalone mode...");
            return run_standalone(config, &cli);
        }
        None => {
            // Default: run tray client
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate tray client (default mode)...");
            log::info!("To run as daemon: caffeinate daemon");
            log::info!("For CLI control: caffeinate cli <command>");

            // Run tray with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            return runtime.block_on(async {
                match client::tray_client::TrayClient::new(config).await {
                    Ok(tray) => {
                        log::info!("Caffeinate tray client created. Click to toggle.");
                        tray.run().await.context("Tray error")
                    }
                    Err(e) => {
                        log::warn!("Failed to create tray client: {}", e);
                        log::info!("Start the daemon with: caffeinate daemon");
                        Err(anyhow::anyhow!("Failed to create tray"))
                    }
                }
            });
        }
    }
}

/// Run in standalone mode (monolithic, backward compatibility)
fn run_standalone(config: AppConfig, cli: &Cli) -> anyhow::Result<()> {
    // Run with tokio runtime
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    runtime.block_on(async {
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

            // Keep running
            std::future::pending::<()>().await;

        } else if cli.minimal_tray {
            // Use minimal tray implementation
            log::info!("Using minimal tray implementation");
            match MinimalTray::new(config.clone()) {
                Ok(tray) => {
                    log::info!("Caffeinate minimal tray created. Click to toggle.");
                    tray.spawn_tray().await.map_err(|e| anyhow::anyhow!("Tray error: {}", e))?;
                }
                Err(e) => {
                    log::error!("Failed to create minimal tray: {}", e);
                    return Err(anyhow::anyhow!("Failed to create tray"));
                }
            }
        } else {
            // Use full-featured SystemTray (original standalone tray)
            log::info!("Using full-featured system tray");
            match SystemTray::new(config.clone()) {
                Ok(tray) => {
                    log::info!("Caffeinate system tray created. Click to toggle.");
                    tray.spawn_tray().await.map_err(|e| anyhow::anyhow!("Tray error: {}", e))?;
                }
                Err(e) => {
                    log::warn!("Failed to create system tray ({}), falling back to background mode", e);

                    // Fallback to background mode
                    let mut wayland_inhibitor = crate::wayland::WaylandInhibitor::new()
                        .context("Failed to initialize Wayland inhibitor")?;

                    if let Ok(state) = wayland_inhibitor.toggle_inhibitor() {
                        log::info!("Wayland idle inhibitor is now {}", if state { "ACTIVE" } else { "INACTIVE" });
                        log::info!("Caffeinate is running in background mode. Use Ctrl+C or 'pkill caffeinate' to stop.");

                        // Keep running
                        std::future::pending::<()>().await;
                    } else {
                        log::error!("Failed to activate Wayland idle inhibitor");
                        return Err(anyhow::anyhow!("Failed to activate idle inhibitor"));
                    }
                }
            }
        }

        Ok(())
    })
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
