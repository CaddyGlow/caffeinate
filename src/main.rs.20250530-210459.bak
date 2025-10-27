use std::env;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wayland_client::protocol::{wl_compositor::WlCompositor, wl_registry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use clap::{Parser, Subcommand};
use ksni::{Tray, TrayMethods};
use serde::{Deserialize, Serialize};

#[derive(Parser)]
#[command(name = "caffeinate")]
#[command(about = "A Wayland idle inhibitor with system tray")]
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
}

#[derive(Subcommand)]
enum Commands {
    /// Generate default config file
    InitConfig,
    /// Show current config
    ShowConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct Config {
    icons: IconConfig,
    theme: ThemeConfig,
    behavior: BehaviorConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct IconConfig {
    /// Active state icon (Nerd Font or Unicode)
    active: String,
    /// Inactive state icon (Nerd Font or Unicode)
    inactive: String,
    /// Use Nerd Font icons instead of pixmap
    use_nerd_font: bool,
    /// Fallback system icon name for active state
    system_active: String,
    /// Fallback system icon name for inactive state
    system_inactive: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct ThemeConfig {
    /// Auto-detect system theme
    auto_detect: bool,
    /// Force dark theme (overrides auto_detect)
    force_dark: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct BehaviorConfig {
    /// Auto-disable timeout in minutes (0 = disabled)
    auto_disable_timeout: u64,
    /// Show notifications when toggling
    show_notifications: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            icons: IconConfig {
                active: "󰅶".into(),   // Nerd Font coffee filled
                inactive: "󰅷".into(), // Nerd Font coffee outline
                use_nerd_font: true,
                system_active: "caffeine-cup-full".into(),
                system_inactive: "caffeine-cup-empty".into(),
            },
            theme: ThemeConfig {
                auto_detect: true,
                force_dark: false,
            },
            behavior: BehaviorConfig {
                auto_disable_timeout: 0, // No timeout by default
                show_notifications: true,
            },
        }
    }
}

#[derive(Debug)]
struct AppData {
    idle_inhibit_manager: Option<ZwpIdleInhibitManagerV1>,
    compositor: Option<WlCompositor>,
    inhibitor: Option<ZwpIdleInhibitorV1>,
    surface: Option<WlSurface>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for AppData {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<AppData>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match &interface[..] {
                "zwp_idle_inhibit_manager_v1" => {
                    let manager =
                        registry.bind::<ZwpIdleInhibitManagerV1, _, _>(name, version, qh, ());
                    state.idle_inhibit_manager = Some(manager);
                }
                "wl_compositor" => {
                    let compositor = registry.bind::<WlCompositor, _, _>(name, version, qh, ());
                    state.compositor = Some(compositor);
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<ZwpIdleInhibitManagerV1, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitManagerV1,
        _: <ZwpIdleInhibitManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpIdleInhibitorV1, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitorV1,
        _: <ZwpIdleInhibitorV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCompositor, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for AppData {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[derive(Debug)]
struct WaylandInhibitor {
    _conn: Connection,
    app_data: AppData,
    qh: QueueHandle<AppData>,
}

impl WaylandInhibitor {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::connect_to_env()?;
        let display = conn.display();
        let mut event_queue = conn.new_event_queue();
        let qh = event_queue.handle();

        let mut app_data = AppData {
            idle_inhibit_manager: None,
            compositor: None,
            inhibitor: None,
            surface: None,
        };

        let _registry = display.get_registry(&qh, ());
        event_queue.roundtrip(&mut app_data)?;

        if app_data.idle_inhibit_manager.is_none() {
            return Err("Compositor doesn't support idle inhibit protocol".into());
        }

        Ok(Self {
            _conn: conn,
            app_data,
            qh,
        })
    }

    fn toggle_inhibitor(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        if self.app_data.inhibitor.is_some() {
            // Disable
            if let Some(inhibitor) = self.app_data.inhibitor.take() {
                inhibitor.destroy();
            }
            if let Some(surface) = self.app_data.surface.take() {
                surface.destroy();
            }
            Ok(false)
        } else {
            // Enable
            if let (Some(manager), Some(compositor)) = (
                &self.app_data.idle_inhibit_manager,
                &self.app_data.compositor,
            ) {
                let surface = compositor.create_surface(&self.qh, ());
                let inhibitor = manager.create_inhibitor(&surface, &self.qh, ());

                self.app_data.surface = Some(surface);
                self.app_data.inhibitor = Some(inhibitor);
                Ok(true)
            } else {
                Err("Wayland components not available".into())
            }
        }
    }
}

#[derive(Debug)]
struct CaffeinateTray {
    is_active: bool,
    config: Config,
    wayland_handle: Arc<Mutex<Option<WaylandInhibitor>>>,
    timeout_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl CaffeinateTray {
    fn new(config: Config) -> Result<Self, Box<dyn std::error::Error>> {
        let wayland_inhibitor = WaylandInhibitor::new()?;

        Ok(Self {
            is_active: false,
            config,
            wayland_handle: Arc::new(Mutex::new(Some(wayland_inhibitor))),
            timeout_handle: Arc::new(Mutex::new(None)),
        })
    }

    fn toggle_caffeine(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut wayland_guard = self.wayland_handle.lock().unwrap();
        if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
            let new_state = inhibitor.toggle_inhibitor()?;
            self.is_active = new_state;

            drop(wayland_guard);
            if new_state {
                if self.config.behavior.show_notifications {
                    println!("☕ Caffeinate enabled - preventing idle/sleep");
                }
                self.start_timeout();
            } else {
                if self.config.behavior.show_notifications {
                    println!("😴 Caffeinate disabled - allowing idle/sleep");
                }
                self.cancel_timeout();
            }
        }
        Ok(())
    }

    fn start_timeout(&mut self) {
        if self.config.behavior.auto_disable_timeout == 0 {
            return; // No timeout configured
        }

        self.cancel_timeout(); // Cancel any existing timeout

        let timeout_duration = Duration::from_secs(self.config.behavior.auto_disable_timeout * 60);
        let wayland_handle = Arc::clone(&self.wayland_handle);
        let show_notifications = self.config.behavior.show_notifications;

        let handle = tokio::spawn(async move {
            tokio::time::sleep(timeout_duration).await;

            // Auto-disable after timeout
            let mut wayland_guard = wayland_handle.lock().unwrap();
            if let Some(ref mut inhibitor) = wayland_guard.as_mut() {
                if let Ok(false) = inhibitor.toggle_inhibitor() {
                    if show_notifications {
                        println!("⏰ Auto-disabled caffeinate after timeout");
                    }
                }
            }
        });

        *self.timeout_handle.lock().unwrap() = Some(handle);
    }

    fn cancel_timeout(&self) {
        if let Some(handle) = self.timeout_handle.lock().unwrap().take() {
            handle.abort();
        }
    }

    fn get_is_dark_theme(&self) -> bool {
        if self.config.theme.force_dark {
            return true;
        }
        if self.config.theme.auto_detect {
            return detect_dark_theme();
        }
        false
    }
}

impl Tray for CaffeinateTray {
    fn id(&self) -> String {
        "caffeinate".into()
    }

    fn title(&self) -> String {
        let status = if self.is_active { "Active" } else { "Inactive" };
        let timeout_info = if self.is_active && self.config.behavior.auto_disable_timeout > 0 {
            format!(" ({}m timeout)", self.config.behavior.auto_disable_timeout)
        } else {
            String::new()
        };
        format!("Caffeinate ({}){}", status, timeout_info)
    }

    fn icon_name(&self) -> String {
        if self.config.icons.use_nerd_font {
            if self.is_active {
                self.config.icons.active.clone()
            } else {
                self.config.icons.inactive.clone()
            }
        } else {
            if self.is_active {
                self.config.icons.system_active.clone()
            } else {
                self.config.icons.system_inactive.clone()
            }
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        if self.config.icons.use_nerd_font {
            vec![] // Use icon_name instead
        } else {
            vec![create_icon(self.is_active, self.get_is_dark_theme())]
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if let Err(e) = self.toggle_caffeine() {
            eprintln!("Error toggling caffeine: {}", e);
        }
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        if let Err(e) = self.toggle_caffeine() {
            eprintln!("Error toggling caffeine: {}", e);
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let toggle_text = if self.is_active { "Disable" } else { "Enable" };
        let status_text = if self.is_active {
            format!(
                "Status: Active ☕{}",
                if self.config.behavior.auto_disable_timeout > 0 {
                    format!(" ({}m timeout)", self.config.behavior.auto_disable_timeout)
                } else {
                    String::new()
                }
            )
        } else {
            "Status: Inactive 😴".into()
        };

        vec![
            StandardItem {
                label: status_text,
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: toggle_text.into(),
                icon_name: if self.is_active {
                    "media-playback-pause"
                } else {
                    "media-playback-start"
                }
                .into(),
                activate: Box::new(|this: &mut Self| {
                    if let Err(e) = this.toggle_caffeine() {
                        eprintln!("Error toggling caffeine: {}", e);
                    }
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "About".into(),
                icon_name: "help-about".into(),
                activate: Box::new(|this: &mut Self| {
                    println!("Caffeinate - Wayland Idle Inhibitor");
                    println!(
                        "Icons: {} | Theme: {}",
                        if this.config.icons.use_nerd_font {
                            "Nerd Font"
                        } else {
                            "Pixmap"
                        },
                        if this.get_is_dark_theme() {
                            "Dark"
                        } else {
                            "Light"
                        }
                    );
                    if this.config.behavior.auto_disable_timeout > 0 {
                        println!(
                            "Auto-disable timeout: {} minutes",
                            this.config.behavior.auto_disable_timeout
                        );
                    }
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn detect_dark_theme() -> bool {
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

fn create_icon(is_active: bool, is_dark_theme: bool) -> ksni::Icon {
    let width = 32;
    let height = 32;
    let mut data = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        for x in 0..width {
            let (r, g, b, a) = if is_active {
                // Active state - coffee cup with steam
                if is_cup_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (222, 184, 135, 255) // Light brown for dark theme
                    } else {
                        (139, 69, 19, 255) // Dark brown for light theme
                    }
                } else if is_steam_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (255, 255, 255, 200) // White steam for dark theme
                    } else {
                        (128, 128, 128, 180) // Gray steam for light theme
                    }
                } else {
                    (0, 0, 0, 0) // Transparent
                }
            } else {
                // Inactive state - empty cup outline
                if is_cup_outline(x, y, width, height) {
                    if is_dark_theme {
                        (200, 200, 200, 255) // Light gray for dark theme
                    } else {
                        (64, 64, 64, 255) // Dark gray for light theme
                    }
                } else {
                    (0, 0, 0, 0) // Transparent
                }
            };
            data.extend_from_slice(&[b, g, r, a]); // BGRA format
        }
    }

    ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    }
}

fn is_cup_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 2.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup body and handle
    (dx < 8.0 && dy > -4.0 && dy < 6.0) || // Main cup body
    (dy > 6.0 && dy < 8.0 && dx < 10.0) || // Base
    (dx > 8.0 && dx < 12.0 && dy > -2.0 && dy < 2.0) // Handle
}

fn is_cup_outline(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 2.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup outline only
    ((dx >= 7.0 && dx <= 8.0) && dy > -4.0 && dy < 6.0) || // Sides
    (dy >= 5.0 && dy <= 6.0 && dx < 8.0) ||               // Top rim
    (dy >= 7.0 && dy <= 8.0 && dx < 10.0) ||              // Base
    ((dx >= 11.0 && dx <= 12.0) && dy > -2.0 && dy < 2.0) // Handle
}

fn is_steam_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 - 6.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Simple steam lines
    (dx < 1.0 && dy > -8.0 && dy < 0.0 && (y % 3 == 0))
        || (dx > 2.0 && dx < 3.0 && dy > -6.0 && dy < 2.0 && (y % 4 == 1))
        || (dx > 4.0 && dx < 5.0 && dy > -7.0 && dy < 1.0 && (y % 3 == 2))
}

fn load_config() -> Result<Config, Box<dyn std::error::Error>> {
    let config_dir = dirs::config_dir()
        .ok_or("Could not find config directory")?
        .join("caffeinate");

    std::fs::create_dir_all(&config_dir)?;
    let config_path = config_dir.join("config.toml");

    if config_path.exists() {
        let content = fs::read_to_string(&config_path)?;
        Ok(toml::from_str(&content)?)
    } else {
        let default_config = Config::default();
        save_config(&default_config)?;
        println!("Created default config at: {}", config_path.display());
        Ok(default_config)
    }
}

fn save_config(config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    let config_dir = dirs::config_dir()
        .ok_or("Could not find config directory")?
        .join("caffeinate");

    std::fs::create_dir_all(&config_dir)?;
    let config_path = config_dir.join("config.toml");

    let toml_string = toml::to_string_pretty(config)?;
    fs::write(&config_path, toml_string)?;
    Ok(())
}

fn show_config(config: &Config) {
    println!("Current Configuration:");
    println!("======================");
    println!("Icons:");
    println!(
        "  Active: {} ({})",
        config.icons.active,
        if config.icons.use_nerd_font {
            "Nerd Font"
        } else {
            "System"
        }
    );
    println!(
        "  Inactive: {} ({})",
        config.icons.inactive,
        if config.icons.use_nerd_font {
            "Nerd Font"
        } else {
            "System"
        }
    );
    println!("  Use Nerd Font: {}", config.icons.use_nerd_font);
    println!("Theme:");
    println!("  Auto-detect: {}", config.theme.auto_detect);
    println!("  Force dark: {}", config.theme.force_dark);
    println!("Behavior:");
    println!(
        "  Auto-disable timeout: {} minutes",
        config.behavior.auto_disable_timeout
    );
    println!(
        "  Show notifications: {}",
        config.behavior.show_notifications
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::InitConfig) => {
            let config = Config::default();
            save_config(&config)?;
            println!("Default config created at ~/.config/caffeinate/config.toml");
            return Ok(());
        }
        Some(Commands::ShowConfig) => {
            let config = load_config()?;
            show_config(&config);
            return Ok(());
        }
        None => {}
    }

    let mut config = load_config()?;

    // Apply CLI overrides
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
    if let Some(icon) = cli.icon_active {
        config.icons.active = icon;
    }
    if let Some(icon) = cli.icon_inactive {
        config.icons.inactive = icon;
    }
    if let Some(timeout) = cli.timeout {
        config.behavior.auto_disable_timeout = timeout;
    }

    println!("🚀 Starting Caffeinate...");

    let tray = CaffeinateTray::new(config)?;
    let handle = tray.spawn().await?;

    println!("☕ Caffeinate is running in system tray");
    println!("   Left/Right click to toggle");
    println!("   Right click for menu");
    println!("   Press Ctrl+C to quit");

    // Handle Ctrl+C gracefully
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            println!("\n👋 Shutting down Caffeinate...");
        }
        _ = std::future::pending::<()>() => {}
    }

    Ok(())
}
