# Systemd User Service

This directory contains a systemd user service for running the Caffeinate daemon in the background.

## Installation

### Automatic Installation

Run the installation script from this directory:

```bash
cd contrib/systemd
./install.sh
```

### Manual Installation

1. Copy the service file to your systemd user directory:

```bash
mkdir -p ~/.config/systemd/user
cp caffeinate.service ~/.config/systemd/user/
```

2. Reload the systemd daemon:

```bash
systemctl --user daemon-reload
```

## Usage

### Start the daemon

```bash
systemctl --user start caffeinate
```

### Stop the daemon

```bash
systemctl --user stop caffeinate
```

### Enable automatic start on login

```bash
systemctl --user enable caffeinate
```

### Disable automatic start

```bash
systemctl --user disable caffeinate
```

### Check daemon status

```bash
systemctl --user status caffeinate
```

### View logs

```bash
# Follow live logs
journalctl --user -u caffeinate -f

# View recent logs
journalctl --user -u caffeinate -n 50
```

## Using with the Tray Client

Once the daemon is running as a systemd service, you can:

1. **Use the tray client:**
   ```bash
   caffeinate tray
   ```
   Add this to your desktop environment's autostart

2. **Use CLI commands:**
   ```bash
   caffeinate cli enable
   caffeinate cli disable
   caffeinate cli status
   caffeinate cli set-timeout 30
   ```

## Troubleshooting

### Daemon won't start

Check the logs:
```bash
journalctl --user -u caffeinate -n 50
```

Common issues:
- **Wayland not available**: Ensure you're running a Wayland compositor
- **Binary not found**: Update `ExecStart` path in the service file
- **D-Bus connection failed**: Ensure D-Bus session bus is available

### Multiple instances

The service uses D-Bus name ownership to prevent multiple instances. Only one daemon can run at a time.

### Service file location

The service file should be at:
```
~/.config/systemd/user/caffeinate.service
```

## Configuration

The daemon reads configuration from:
```
~/.config/caffeinate/config.toml
```

Create a default config with:
```bash
caffeinate init-config
```
