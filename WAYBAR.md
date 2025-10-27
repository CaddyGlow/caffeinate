# Waybar Integration

Caffeinate includes a Waybar module that provides real-time status updates via D-Bus signals.

## Features

- Real-time status updates (no polling required)
- JSON output format for Waybar custom modules
- Click actions for toggling, enabling, disabling, and setting timeouts
- Theme-aware icons from your config
- Tooltip with current status and timeout information

## Installation

Build the project:

```bash
cargo build --release
```

The Waybar module binary will be available at:
```bash
target/release/caffeinate-waybar
```

Copy it to your PATH (optional):
```bash
sudo cp target/release/caffeinate-waybar /usr/local/bin/
```

## Waybar Configuration

Add this to your Waybar config (`~/.config/waybar/config`):

```json
{
    "modules-right": ["custom/caffeinate"],

    "custom/caffeinate": {
        "exec": "caffeinate-waybar",
        "return-type": "json",
        "interval": "once",
        "on-click": "caffeinate-waybar toggle",
        "on-click-right": "caffeinate-waybar disable",
        "on-click-middle": "caffeinate-waybar timeout"
    }
}
```

### Click Actions

The module supports the following actions:

- **Left click** (`on-click`): Toggle the idle inhibitor
- **Right click** (`on-click-right`): Disable the idle inhibitor
- **Middle click** (`on-click-middle`): Set auto-disable timeout (opens dialog)

You can also use:
- `caffeinate-waybar enable` - Enable the idle inhibitor
- `caffeinate-waybar disable` - Disable the idle inhibitor
- `caffeinate-waybar toggle` - Toggle the idle inhibitor state
- `caffeinate-waybar timeout` - Prompt for timeout value

### Custom Actions

You can customize the click actions in your Waybar config:

```json
"custom/caffeinate": {
    "exec": "caffeinate-waybar",
    "return-type": "json",
    "interval": "once",
    "on-click": "caffeinate cli toggle",
    "on-click-right": "caffeinate cli set-timeout 30",
    "on-click-middle": "notify-send 'Caffeinate' 'Use left click to toggle'"
}
```

## Styling

Add custom styles to your Waybar CSS (`~/.config/waybar/style.css`):

```css
#custom-caffeinate {
    padding: 0 10px;
    margin: 0 5px;
    border-radius: 5px;
}

#custom-caffeinate.active {
    color: #a6e3a1;
    background-color: rgba(166, 227, 161, 0.1);
}

#custom-caffeinate.inactive {
    color: #94e2d5;
    background-color: rgba(148, 226, 213, 0.1);
}

#custom-caffeinate.error {
    color: #f38ba8;
    background-color: rgba(243, 139, 168, 0.1);
}
```

## Output Format

The module outputs JSON in the following format:

```json
{
    "text": "☕",
    "tooltip": "Caffeinate: Active (auto-disable in 30 min)",
    "class": "active",
    "alt": "active"
}
```

### States

- **active**: Idle inhibitor is enabled
- **inactive**: Idle inhibitor is disabled
- **error**: Daemon is not running

## Requirements

- Caffeinate daemon must be running
- D-Bus session bus access
- (Optional) zenity or kdialog for timeout dialog

## Starting the Daemon

Make sure the daemon is running before using the Waybar module:

```bash
# Start daemon
caffeinate daemon

# Or use systemd (if installed)
systemctl --user start caffeinate.service
systemctl --user enable caffeinate.service
```

## Troubleshooting

### Module shows "error" state

The daemon is not running. Start it with:
```bash
caffeinate daemon
```

### Module doesn't update

If the module doesn't update in real-time, check that:
1. The daemon is running
2. D-Bus session bus is accessible
3. Waybar has proper permissions

### Timeout dialog doesn't appear

Install either zenity or kdialog:
```bash
# Arch Linux
sudo pacman -S zenity

# Debian/Ubuntu
sudo apt install zenity
```

## Icon Configuration

The module uses icons from your Caffeinate config (`~/.config/caffeinate/config.toml`):

```toml
[icons]
active = "☕"
inactive = "💤"
use_nerd_font = false
```

You can use:
- Unicode emojis (default)
- Nerd Font icons (set `use_nerd_font = true`)
- Custom text

Example with Nerd Font icons:
```toml
[icons]
active = ""
inactive = ""
use_nerd_font = true
```
