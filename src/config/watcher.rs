/// Config file watcher for automatic reload on changes
use crate::config::AppConfig;
use crate::error::Result;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher as NotifyWatcher};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;

/// Spawn a config file watcher that notifies when the config changes
///
/// Returns a receiver that will receive the new config when it changes.
/// The watcher runs in a background task and will stop when the receiver is dropped.
pub fn spawn_config_watcher() -> Result<mpsc::UnboundedReceiver<AppConfig>> {
    let (tx, rx) = mpsc::unbounded_channel();

    let config_path = get_config_path()?;

    tokio::spawn(async move {
        if let Err(e) = watch_config_file(config_path, tx).await {
            log::error!("Config watcher error: {}", e);
        }
    });

    Ok(rx)
}

/// Get the config file path
fn get_config_path() -> Result<PathBuf> {
    dirs::config_dir()
        .ok_or_else(|| crate::error::CaffeinateError::Config {
            message: "Could not find config directory".into(),
        })
        .map(|dir| dir.join("caffeinate").join("config.toml"))
}

/// Watch the config file and send updates through the channel
async fn watch_config_file(
    config_path: PathBuf,
    tx: mpsc::UnboundedSender<AppConfig>,
) -> Result<()> {
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    // Create the watcher
    let event_tx_clone = event_tx.clone();
    let mut watcher = RecommendedWatcher::new(
        move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let _ = event_tx_clone.send(event);
            }
        },
        notify::Config::default(),
    )
    .map_err(|e| crate::error::CaffeinateError::Config {
        message: format!("Failed to create file watcher: {}", e),
    })?;

    // Watch the config file
    if let Some(parent) = config_path.parent() {
        watcher
            .watch(parent, RecursiveMode::NonRecursive)
            .map_err(|e| crate::error::CaffeinateError::Config {
                message: format!("Failed to watch config directory: {}", e),
            })?;

        log::info!("Watching config file: {}", config_path.display());
    }

    // Track last reload time to debounce multiple events
    let mut last_reload = std::time::Instant::now();
    let debounce_duration = Duration::from_millis(500);

    // Keep the watcher alive and process events
    while let Some(event) = event_rx.recv().await {
        // Check if the event is for our config file
        let is_config_event = event.paths.iter().any(|p| p == &config_path);

        if !is_config_event {
            continue;
        }

        // Check if this is a write/modify event
        let is_write_event = matches!(
            event.kind,
            notify::EventKind::Modify(_) | notify::EventKind::Create(_)
        );

        if !is_write_event {
            continue;
        }

        // Debounce: skip if we reloaded recently
        let now = std::time::Instant::now();
        if now.duration_since(last_reload) < debounce_duration {
            continue;
        }

        // Wait a bit for the write to complete
        sleep(Duration::from_millis(100)).await;

        // Try to reload the config
        match tokio::task::spawn_blocking(|| AppConfig::load()).await {
            Ok(Ok(new_config)) => {
                log::info!("Config file changed, reloading...");
                last_reload = now;

                if tx.send(new_config).is_err() {
                    log::debug!("Config watcher receiver dropped, stopping watcher");
                    break;
                }
            }
            Ok(Err(e)) => {
                log::error!("Failed to reload config: {}", e);
            }
            Err(e) => {
                log::error!("Failed to spawn config reload task: {}", e);
            }
        }
    }

    // Keep watcher alive until the loop exits
    drop(watcher);
    Ok(())
}
