#!/bin/bash
# Install script for Caffeinate systemd user service

set -e

SERVICE_FILE="caffeinate.service"
SYSTEMD_USER_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
CARGO_BIN_DIR="${CARGO_HOME:-$HOME/.cargo}/bin/caffeinate"

echo "Installing Caffeinate systemd user service..."

# Create systemd user directory if it doesn't exist
mkdir -p "$SYSTEMD_USER_DIR"

# Copy service file
cp "$SERVICE_FILE" "$SYSTEMD_USER_DIR/"
echo "✓ Service file installed to $SYSTEMD_USER_DIR/$SERVICE_FILE"

# Reload systemd daemon
systemctl --user daemon-reload
echo "✓ Systemd user daemon reloaded"

echo ""
echo "Installation complete!"
echo ""
echo "To start the daemon now:"
echo "  systemctl --user start caffeinate"
echo ""
echo "To enable automatic start on login:"
echo "  systemctl --user enable caffeinate"
echo ""
echo "To check status:"
echo "  systemctl --user status caffeinate"
echo ""
echo "To view logs:"
echo "  journalctl --user -u caffeinate -f"
