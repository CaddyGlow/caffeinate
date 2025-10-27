/// Waybar module binary for Caffeinate
///
/// This is a separate binary that provides Waybar integration via D-Bus.
/// It connects to the caffeinate daemon and outputs JSON status updates.
use caffeinate::waybar;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // Initialize logging
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("error")).init();

    // Run the waybar module
    if let Err(e) = waybar::run().await {
        log::error!("Waybar module error: {}", e);
        std::process::exit(1);
    }
}
