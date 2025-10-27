/// Systemd user service management for Caffeinate
use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const SERVICE_TEMPLATE: &str = include_str!("../../contrib/systemd/caffeinate.service");
const SERVICE_NAME: &str = "caffeinate.service";

/// Get the systemd user directory path
fn get_systemd_user_dir() -> Result<PathBuf> {
    let config_home = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| {
        let home = std::env::var("HOME").expect("HOME environment variable not set");
        format!("{}/.config", home)
    });

    Ok(PathBuf::from(config_home).join("systemd/user"))
}

/// Get the path to the service file in systemd directory
fn get_service_path() -> Result<PathBuf> {
    Ok(get_systemd_user_dir()?.join(SERVICE_NAME))
}

/// Get the current binary path
fn get_binary_path() -> Result<String> {
    let exe_path =
        std::env::current_exe().context("Failed to determine current executable path")?;

    exe_path
        .to_str()
        .map(|s| s.to_string())
        .context("Binary path contains invalid UTF-8")
}

/// Run a systemctl command
fn run_systemctl(args: &[&str]) -> Result<()> {
    let output = Command::new("systemctl")
        .args(args)
        .output()
        .context("Failed to execute systemctl. Is systemd available?")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("systemctl command failed: {}", stderr);
    }

    Ok(())
}

/// Install the systemd user service
pub fn install() -> Result<()> {
    println!("Installing Caffeinate systemd user service...");
    println!();

    // Get paths
    let systemd_dir = get_systemd_user_dir()?;
    let service_path = get_service_path()?;
    let binary_path = get_binary_path()?;

    // Check if already installed
    if service_path.exists() {
        println!(
            "WARNING: Service file already exists at: {}",
            service_path.display()
        );
        print!("         Overwrite? (y/N): ");
        use std::io::{self, Write};
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        if !input.trim().eq_ignore_ascii_case("y") {
            println!("Installation cancelled.");
            return Ok(());
        }
    }

    // Create systemd user directory
    fs::create_dir_all(&systemd_dir).context("Failed to create systemd user directory")?;
    println!("[*] Systemd user directory: {}", systemd_dir.display());

    // Prepare service content with correct binary path
    let service_content = SERVICE_TEMPLATE.replace("%h/.cargo/bin/caffeinate", &binary_path);

    // Write service file
    fs::write(&service_path, service_content).context("Failed to write service file")?;
    println!("[*] Service file installed: {}", service_path.display());

    // Reload systemd daemon
    run_systemctl(&["--user", "daemon-reload"]).context("Failed to reload systemd daemon")?;
    println!("[*] Systemd daemon reloaded");

    // Enable service
    run_systemctl(&["--user", "enable", "caffeinate"]).context("Failed to enable service")?;
    println!("[*] Service enabled (will start on login)");

    // Start service
    run_systemctl(&["--user", "start", "caffeinate"]).context("Failed to start service")?;
    println!("[*] Service started");

    println!();
    println!("Installation complete!");
    println!();
    println!("Useful commands:");
    println!("  caffeinate cli status            # Check if inhibitor is active");
    println!("  systemctl --user status caffeinate  # Check service status");
    println!("  journalctl --user -u caffeinate -f  # View live logs");
    println!("  caffeinate systemd uninstall     # Uninstall the service");

    Ok(())
}

/// Uninstall the systemd user service
pub fn uninstall() -> Result<()> {
    println!("Uninstalling Caffeinate systemd user service...");
    println!();

    let service_path = get_service_path()?;

    // Check if service exists
    if !service_path.exists() {
        println!("Service is not installed at: {}", service_path.display());
        return Ok(());
    }

    // Stop service (ignore errors if not running)
    print!("Stopping service... ");
    match run_systemctl(&["--user", "stop", "caffeinate"]) {
        Ok(_) => println!("OK"),
        Err(_) => println!("(not running)"),
    }

    // Disable service (ignore errors if not enabled)
    print!("Disabling service... ");
    match run_systemctl(&["--user", "disable", "caffeinate"]) {
        Ok(_) => println!("OK"),
        Err(_) => println!("(not enabled)"),
    }

    // Remove service file
    fs::remove_file(&service_path).context("Failed to remove service file")?;
    println!("[*] Service file removed: {}", service_path.display());

    // Reload systemd daemon
    run_systemctl(&["--user", "daemon-reload"]).context("Failed to reload systemd daemon")?;
    println!("[*] Systemd daemon reloaded");

    println!();
    println!("Uninstallation complete!");
    println!();
    println!("Note: Configuration preserved at ~/.config/caffeinate/config.toml");
    println!("      To remove config: rm -rf ~/.config/caffeinate/");

    Ok(())
}

/// Show the status of the systemd service
pub fn status() -> Result<()> {
    let service_path = get_service_path()?;

    println!("Caffeinate Systemd Service Status");
    println!("═══════════════════════════════════");
    println!();

    // Check if installed
    let installed = service_path.exists();
    println!(
        "Service file: {}",
        if installed {
            "Installed"
        } else {
            "Not installed"
        }
    );

    if installed {
        println!("  Location: {}", service_path.display());
    }

    // Only check systemd status if installed
    if installed {
        println!();
        println!("Systemd status:");

        // Run systemctl status and display output
        let output = Command::new("systemctl")
            .args(["--user", "status", "caffeinate", "--no-pager"])
            .output()
            .context("Failed to execute systemctl")?;

        println!("{}", String::from_utf8_lossy(&output.stdout));
    } else {
        println!();
        println!("To install: caffeinate systemd install");
    }

    Ok(())
}
