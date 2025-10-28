use anyhow::Context;
use caffeinate::{client, config, daemon};
use clap::{Parser, Subcommand};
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

    /// Run in background mode (no tray UI)
    #[arg(long)]
    background: bool,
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
    /// Systemd user service management
    #[command(subcommand)]
    Systemd(SystemdCommand),
}

#[derive(Subcommand)]
enum SystemdCommand {
    /// Install and enable the systemd user service
    Install,
    /// Stop, disable, and remove the systemd user service
    Uninstall,
    /// Show the status of the systemd service
    Status,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Initialize logging
    let log_level = if cli.verbose { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(log_level)).init();

    match cli.command {
        Some(Commands::InitConfig) => {
            let config = AppConfig::default();
            config.save().context("Failed to save config")?;
            println!("Default config created at ~/.config/caffeinate/config.toml");
            Ok(())
        }
        Some(Commands::ShowConfig) => {
            let config = AppConfig::load().context("Failed to load config")?;
            println!("{:#?}", config);
            Ok(())
        }
        Some(Commands::Daemon { with_tray }) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate daemon...");

            if with_tray {
                log::info!("Also starting tray client...");
                run_daemon_with_tray(config, log::Level::Error, cli.background).await
            } else {
                daemon::run_daemon(config).await.context("Daemon failed")
            }
        }
        Some(Commands::Tray {
            daemon: start_daemon,
        }) => {
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate tray client...");

            if start_daemon {
                log::info!("Also starting daemon...");
                run_daemon_with_tray(config, log::Level::Error, cli.background).await
            } else {
                run_tray_only(config, cli.background).await
            }
        }
        Some(Commands::Cli(cli_cmd)) => client::cli::run_cli(cli_cmd)
            .await
            .context("CLI command failed"),
        Some(Commands::Systemd(systemd_cmd)) => match systemd_cmd {
            SystemdCommand::Install => caffeinate::systemd::install(),
            SystemdCommand::Uninstall => caffeinate::systemd::uninstall(),
            SystemdCommand::Status => caffeinate::systemd::status(),
        },
        None => {
            // Default: run tray client with daemon
            let mut config = AppConfig::load().context("Failed to load configuration")?;
            apply_cli_overrides(&mut config, &cli);

            log::info!("Starting Caffeinate (tray + daemon)...");
            log::info!("Use 'caffeinate daemon' for daemon only");
            log::info!("Use 'caffeinate tray' for tray only");
            log::info!("Use 'caffeinate cli <command>' for CLI control");

            run_daemon_with_tray(config, log::Level::Warn, cli.background).await
        }
    }
}

fn apply_cli_overrides(config: &mut AppConfig, cli: &Cli) {
    if cli.dark {
        config.icons.embedded.force_dark = true;
        config.icons.embedded.auto_detect = false;
    }
    if cli.light {
        config.icons.embedded.force_dark = false;
        config.icons.embedded.auto_detect = false;
    }
    if cli.use_pixmap {
        // --use-pixmap flag is deprecated, but for backward compatibility
        // we switch to embedded icons
        config.icons.active.source = "embedded".to_string();
        config.icons.inactive.source = "embedded".to_string();
    }
    if let Some(ref icon) = cli.icon_active {
        // CLI icon overrides set to font source
        config.icons.active.source = "font".to_string();
        config.icons.active.value = Some(icon.clone());
    }
    if let Some(ref icon) = cli.icon_inactive {
        // CLI icon overrides set to font source
        config.icons.inactive.source = "font".to_string();
        config.icons.inactive.value = Some(icon.clone());
    }
    if let Some(timeout) = cli.timeout {
        config.behavior.auto_disable_timeout = timeout;
    }
}

async fn run_daemon_with_tray(
    config: AppConfig,
    failure_level: log::Level,
    background: bool,
) -> anyhow::Result<()> {
    use tokio::time::{Duration, sleep};

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

    let daemon_config = config.clone();
    let daemon_handle = tokio::spawn(async move {
        if let Err(e) = daemon::run_daemon_with_shutdown(daemon_config, Some(shutdown_rx)).await {
            log::error!("Daemon error: {}", e);
        }
    });

    sleep(Duration::from_millis(500)).await;

    let result = start_tray(config, failure_level, background).await;

    let _ = shutdown_tx.send(());
    let _ = daemon_handle.await;

    result
}

async fn run_tray_only(config: AppConfig, background: bool) -> anyhow::Result<()> {
    start_tray(config, log::Level::Error, background).await
}

async fn start_tray(
    config: AppConfig,
    failure_level: log::Level,
    background: bool,
) -> anyhow::Result<()> {
    if background {
        log::info!("Running in background mode (no tray UI)");
        // Wait for shutdown signal
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm =
            signal(SignalKind::terminate()).context("Failed to set up SIGTERM handler")?;
        let mut sigint =
            signal(SignalKind::interrupt()).context("Failed to set up SIGINT handler")?;

        tokio::select! {
            _ = sigterm.recv() => {
                log::info!("Received SIGTERM");
            }
            _ = sigint.recv() => {
                log::info!("Received SIGINT");
            }
        }

        log::info!("Shutting down background mode...");
        Ok(())
    } else {
        match client::tray_client::TrayClient::new(config).await {
            Ok(tray) => {
                log::info!("Caffeinate tray client created. Click to toggle.");
                tray.run().await.context("Tray error")
            }
            Err(e) => {
                match failure_level {
                    log::Level::Warn => {
                        log::warn!("Failed to create tray client: {}", e);
                        log::info!("To start daemon separately: caffeinate daemon");
                    }
                    _ => log::error!("Failed to create tray client: {}", e),
                }
                Err(anyhow::anyhow!("Failed to create tray"))
            }
        }
    }
}
