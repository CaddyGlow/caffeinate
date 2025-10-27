use anyhow::Context;
use clap::{Parser, Subcommand};

mod client;
mod config;
mod daemon;
mod error;
mod minimal_tray;
mod protocol;
mod tray;
mod utils;
mod waybar;
mod wayland;

use config::AppConfig;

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
}

#[derive(Subcommand)]
enum Commands {
    /// Generate default config file
    InitConfig,
    /// Show current config
    ShowConfig,
    /// Run as daemon (background service)
    Daemon {
        /// Also start the tray client alongside the daemon
        #[arg(long)]
        with_tray: bool,
    },
    /// Run system tray client (connects to daemon)
    Tray {
        /// Also start the daemon if not running
        #[arg(long)]
        daemon: bool,
    },
    /// CLI commands to control the daemon
    #[command(subcommand)]
    Cli(client::cli::CliCommand),
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Initialize logging
    let log_level = if cli.verbose { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(log_level)).init();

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
        Some(Commands::Daemon { with_tray }) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate daemon...");

            // Run daemon with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            if with_tray {
                log::info!("Also starting tray client...");
                return runtime.block_on(async {
                    // Create shutdown channel for daemon
                    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

                    // Start daemon in background
                    let daemon_config = config.clone();
                    let daemon_handle = tokio::spawn(async move {
                        if let Err(e) =
                            daemon::run_daemon_with_shutdown(daemon_config, Some(shutdown_rx)).await
                        {
                            log::error!("Daemon error: {}", e);
                        }
                    });

                    // Give daemon time to start
                    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

                    // Start tray client
                    let result = match client::tray_client::TrayClient::new(config).await {
                        Ok(tray) => {
                            log::info!("Caffeinate tray client created. Click to toggle.");
                            tray.run().await.context("Tray error")
                        }
                        Err(e) => {
                            log::error!("Failed to create tray client: {}", e);
                            Err(anyhow::anyhow!("Failed to create tray"))
                        }
                    };

                    // When tray exits, signal daemon to shut down gracefully
                    let _ = shutdown_tx.send(());
                    let _ = daemon_handle.await;

                    result
                });
            } else {
                return runtime
                    .block_on(async { daemon::run_daemon(config).await.context("Daemon failed") });
            }
        }
        Some(Commands::Tray {
            daemon: start_daemon,
        }) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate tray client...");

            // Run tray with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            if start_daemon {
                log::info!("Also starting daemon...");
                return runtime.block_on(async {
                    // Create shutdown channel for daemon
                    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

                    // Start daemon in background
                    let daemon_config = config.clone();
                    let daemon_handle = tokio::spawn(async move {
                        if let Err(e) =
                            daemon::run_daemon_with_shutdown(daemon_config, Some(shutdown_rx)).await
                        {
                            log::error!("Daemon error: {}", e);
                        }
                    });

                    // Give daemon time to start
                    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

                    // Start tray client
                    let result = match client::tray_client::TrayClient::new(config).await {
                        Ok(tray) => {
                            log::info!("Caffeinate tray client created. Click to toggle.");
                            tray.run().await.context("Tray error")
                        }
                        Err(e) => {
                            log::error!("Failed to create tray client: {}", e);
                            Err(anyhow::anyhow!("Failed to create tray"))
                        }
                    };

                    // When tray exits, signal daemon to shut down gracefully
                    let _ = shutdown_tx.send(());
                    let _ = daemon_handle.await;

                    result
                });
            } else {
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
        None => {
            // Default: run tray client with daemon
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate (tray + daemon)...");
            log::info!("Use 'caffeinate daemon' for daemon only");
            log::info!("Use 'caffeinate tray' for tray only");
            log::info!("Use 'caffeinate cli <command>' for CLI control");

            // Run tray with tokio runtime
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;

            let result = runtime.block_on(async {
                // Create shutdown channel for daemon
                let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

                // Start daemon in background
                let daemon_config = config.clone();
                let daemon_handle = tokio::spawn(async move {
                    if let Err(e) =
                        daemon::run_daemon_with_shutdown(daemon_config, Some(shutdown_rx)).await
                    {
                        log::error!("Daemon error: {}", e);
                    }
                });

                // Give daemon time to start
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

                // Start tray client
                let result = match client::tray_client::TrayClient::new(config).await {
                    Ok(tray) => {
                        log::info!("Caffeinate tray client created. Click to toggle.");
                        tray.run().await.context("Tray error")
                    }
                    Err(e) => {
                        log::warn!("Failed to create tray client: {}", e);
                        log::info!("To start daemon separately: caffeinate daemon");
                        Err(anyhow::anyhow!("Failed to create tray"))
                    }
                };

                // When tray exits, signal daemon to shut down gracefully
                let _ = shutdown_tx.send(());
                let _ = daemon_handle.await;

                result
            });

            // Explicitly shutdown the runtime
            runtime.shutdown_timeout(std::time::Duration::from_secs(1));

            return result;
        }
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
