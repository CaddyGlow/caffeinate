# Caffeinate

A Wayland idle inhibitor with system tray integration, written in Rust. Prevents your desktop from going to sleep or activating the screensaver.

## Features

- 🚀 **Daemon/Client Architecture**: Efficient background service with D-Bus IPC
- 🎨 **System Tray Integration**: Visual status indicator with menu controls
- ⌨️ **Global Keyboard Shortcuts**: Toggle with a hotkey (Hyprland, Sway 1.9+, KDE Plasma 6.2+)
- ⏲️ **Auto-Disable Timer**: Automatically disable after a specified time
- 🎯 **CLI Interface**: Command-line control for scripting and automation
- 🔧 **Configurable**: TOML configuration with theme detection

## Installation

### Build from Source

```bash
# Clone the repository
git clone https://github.com/yourusername/caffeinate
cd caffeinate

# Build with cargo
cargo build --release

# Binary will be at target/release/caffeinate
```

### Using Nix Flakes

```bash
nix develop
cargo build --release
```

## Quick Start

### Start the Daemon

```bash
caffeinate daemon
```

### Start the System Tray

```bash
caffeinate tray
# Or simply:
caffeinate
```

### CLI Commands

```bash
caffeinate cli status              # Show current status
caffeinate cli enable              # Enable idle inhibitor
caffeinate cli disable             # Disable idle inhibitor
caffeinate cli toggle              # Toggle idle inhibitor
caffeinate cli set-timeout 30      # Set auto-disable timeout (minutes)
```

## Configuration

### Initialize Config

```bash
caffeinate init-config
```

This creates `~/.config/caffeinate/config.toml` with default settings.

### Configuration File

Edit `~/.config/caffeinate/config.toml`:

```toml
[icons]
active = "☕"
inactive = "💤"
use_nerd_font = false
# nerd_font_family = "Symbols Nerd Font Mono" # Optional Nerd Font family override
system_active = "caffeine-on"
system_inactive = "caffeine-off"

[theme]
auto_detect = true
force_dark = false

[behavior]
auto_disable_timeout = 0        # Minutes (0 = disabled)
show_notifications = true

[hotkey]
enabled = false                  # Enable global keyboard shortcut
id = "toggle"
app_id = "com.github.caffeinate"
description = "Toggle idle inhibitor"
trigger_description = "Super+Shift+C"
```

### Nerd Font Icons

- Set `use_nerd_font = true` to render the first character of `active` / `inactive` with a font glyph instead of the built-in pixmap.
- Leave `nerd_font_family` unset to use your system's default `monospace` font (via Fontconfig).
- Provide a specific `nerd_font_family` value (e.g. `"Symbols Nerd Font Mono"`) when you want to target a particular Nerd Font face. If that font does not provide the glyph, Caffeinate logs an error and automatically falls back to the built-in tray icon artwork.
- Caffeinate does not cascade through additional fallback fonts—pick a font that contains the glyph you need.

## Global Keyboard Shortcuts

Caffeinate supports global keyboard shortcuts using Wayland's `hyprland-global-shortcuts-v1` protocol.

### Supported Compositors

- **Hyprland**: v0.48+ ✅
- **Sway**: v1.9+ ✅
- **KDE Plasma**: v6.2+ ✅
- **Other compositors**: Check if they support `hyprland-global-shortcuts-v1`

### Setup for Hyprland

1. **Enable in Caffeinate config** (`~/.config/caffeinate/config.toml`):

```toml
[hotkey]
enabled = true
id = "toggle"
app_id = "com.github.caffeinate"
description = "Toggle idle inhibitor"
trigger_description = "Super+Shift+C"
```

2. **Add keybinding to Hyprland config** (`~/.config/hypr/hyprland.conf`):

```conf
# Caffeinate toggle hotkey
bind = SUPER SHIFT, C, global, com.github.caffeinate:toggle
```

3. **Reload Hyprland**:

```bash
hyprctl reload
```

4. **Start the daemon**:

```bash
caffeinate daemon
```

5. **Press Super+Shift+C** to toggle the idle inhibitor!

#### Alternative Keybindings

You can use any key combination:

```conf
# Using Pause/Break key
bind = SUPER, PAUSE, global, com.github.caffeinate:toggle

# Using Ctrl+Alt+C
bind = CTRL ALT, C, global, com.github.caffeinate:toggle

# Using F12
bind = SUPER, F12, global, com.github.caffeinate:toggle
```

#### Verify Registration

Check that the shortcut is registered with Hyprland:

```bash
hyprctl globalshortcuts
```

You should see an entry for `com.github.caffeinate:toggle`.

### Setup for Sway

For Sway 1.9+, the global shortcuts configuration is handled differently. Refer to Sway's documentation for binding global shortcuts.

### How It Works

The global shortcuts protocol is "anonymous" - your application doesn't know which keys trigger it. The compositor manages the actual keybindings:

1. Caffeinate registers a shortcut with an ID (`com.github.caffeinate:toggle`)
2. You bind keys to that ID in your compositor config
3. When you press the keys, the compositor sends an event to Caffeinate
4. Caffeinate toggles the idle inhibitor

The `trigger_description` field is just a hint/suggestion shown in compositor settings - it doesn't enforce the actual keybinding.

## Systemd Integration

### Install Systemd Services

```bash
cd contrib/systemd
./install.sh
```

This installs:
- `caffeinate.service` - Daemon service
- `caffeinate-tray.service` - System tray service

### Manage Services

```bash
# Enable and start daemon
systemctl --user enable caffeinate.service
systemctl --user start caffeinate.service

# Enable and start tray
systemctl --user enable caffeinate-tray.service
systemctl --user start caffeinate-tray.service

# Check status
systemctl --user status caffeinate.service
```

## CLI Options

### Global Options (All Modes)

```bash
--dark                    # Force dark theme
--light                   # Force light theme
--use-pixmap              # Use pixmap icons instead of nerd fonts
--timeout 30              # Auto-disable after 30 minutes (0 = no timeout)
--icon-active "☕"         # Override active icon
--icon-inactive "💤"       # Override inactive icon
```

### Standalone Mode

Run without the daemon (legacy mode):

```bash
caffeinate standalone              # Full standalone mode
caffeinate standalone --no-tray    # Background only, no tray
caffeinate standalone --timeout 30 # Auto-disable after 30 minutes
```

## Architecture

### Daemon/Client Mode (Recommended)

```
┌─────────────────┐
│  Daemon Process │ ← Manages Wayland idle inhibitor
│  (D-Bus Server) │ ← Listens for global shortcuts
└────────┬────────┘
         │ D-Bus IPC
    ┌────┴────┬──────────┐
    │         │          │
┌───▼───┐ ┌──▼──┐ ┌─────▼─────┐
│ Tray  │ │ CLI │ │  Hotkey   │
│Client │ │Tool │ │ (Wayland) │
└───────┘ └─────┘ └───────────┘
```

### Components

- **Daemon** (`src/daemon/`): Background service managing the Wayland inhibitor
- **Tray Client** (`src/client/tray_client.rs`): System tray UI
- **CLI Client** (`src/client/cli.rs`): Command-line interface
- **Hotkey Listener** (`src/wayland/hotkey.rs`): Global shortcut handler
- **D-Bus Protocol** (`src/protocol.rs`): IPC interface definitions

## Dependencies

- **wayland-client** & **wayland-protocols**: Wayland protocol implementation
- **wayland-protocols-hyprland**: Global shortcuts protocol
- **ksni**: System tray (StatusNotifierItem) integration
- **tokio**: Async runtime
- **zbus**: D-Bus communication
- **clap**: Command-line parsing
- **serde** & **toml**: Configuration

## Platform Requirements

- **Wayland**: Requires Wayland compositor (not X11)
- **D-Bus**: Required for daemon/client architecture
- **System Tray**: StatusNotifierItem (SNI) support
- **Global Shortcuts**: `hyprland-global-shortcuts-v1` protocol support (optional)

## Troubleshooting

### Daemon Won't Start

```bash
# Check if daemon is already running
pgrep -a caffeinate

# Kill existing daemon
pkill caffeinate

# Start with debug logging
RUST_LOG=debug caffeinate daemon
```

### Hotkey Not Working

1. **Check compositor version**: Ensure your compositor supports global shortcuts
2. **Verify registration**: Run `hyprctl globalshortcuts` (Hyprland)
3. **Check daemon logs**: Run daemon with `RUST_LOG=info caffeinate daemon`
4. **Verify config**: Ensure `hotkey.enabled = true` in config.toml
5. **Check keybinding syntax**: Make sure your compositor config is correct

### Tray Icon Not Appearing

- Ensure your desktop environment supports StatusNotifierItem (SNI)
- Try using the `--use-pixmap` flag
- Check if other tray apps are working

### Config Not Loading

```bash
# Show current config
caffeinate show-config

# Regenerate config
rm ~/.config/caffeinate/config.toml
caffeinate init-config
```

## Development

### Building

```bash
cargo build          # Debug build
cargo build --release # Release build
```

### Testing

```bash
cargo test           # Run tests
cargo check          # Check without building
cargo clippy         # Lint code
cargo fmt            # Format code
```

### Debug Logging

```bash
RUST_LOG=debug caffeinate daemon
RUST_LOG=info caffeinate tray
```

## License

MIT License - See LICENSE file for details

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

## See Also

- [CLAUDE.md](CLAUDE.md) - Developer guidance for Claude Code
- [WAYBAR.md](WAYBAR.md) - Waybar integration guide
- [contrib/systemd/](contrib/systemd/) - Systemd service files
