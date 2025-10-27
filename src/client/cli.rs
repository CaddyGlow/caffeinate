/// Command-line client for controlling the daemon
use crate::client::dbus_client::DbusClient;
use crate::error::Result;
use clap::Subcommand;

#[derive(Subcommand, Debug)]
pub enum CliCommand {
    /// Enable the idle inhibitor
    Enable,
    /// Disable the idle inhibitor
    Disable,
    /// Toggle the idle inhibitor
    Toggle,
    /// Show the current status
    Status {
        /// Output in JSON format
        #[arg(long)]
        json: bool,
    },
    /// Set the auto-disable timeout in minutes
    SetTimeout {
        /// Timeout in minutes (0 = no timeout)
        minutes: u64,
    },
}

pub async fn run_cli(command: CliCommand) -> Result<()> {
    let client = DbusClient::connect().await?;

    match command {
        CliCommand::Enable => {
            client.enable().await?;
            println!("Idle inhibitor enabled");
        }
        CliCommand::Disable => {
            client.disable().await?;
            println!("Idle inhibitor disabled");
        }
        CliCommand::Toggle => {
            let new_state = client.toggle().await?;
            if new_state {
                println!("Idle inhibitor enabled");
            } else {
                println!("Idle inhibitor disabled");
            }
        }
        CliCommand::Status { json } => {
            let status = client.get_status().await?;

            if json {
                println!(
                    "{{\"active\": {}, \"timeout\": {}}}",
                    status.active, status.timeout
                );
            } else {
                println!(
                    "Status: {}",
                    if status.active { "Active" } else { "Inactive" }
                );
                println!(
                    "Timeout: {}",
                    if status.timeout == 0 {
                        "None".to_string()
                    } else {
                        format!("{} minutes", status.timeout)
                    }
                );
            }
        }
        CliCommand::SetTimeout { minutes } => {
            client.set_timeout(minutes).await?;
            if minutes == 0 {
                println!("Auto-disable timeout removed");
            } else {
                println!("Auto-disable timeout set to {} minutes", minutes);
            }
        }
    }

    Ok(())
}
