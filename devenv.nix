{
  pkgs,
  lib,
  config,
  inputs,
  ...
}:

{
  packages = with pkgs; [
    cargo-edit
    cargo-deny
    cargo-audit
    cargo-tarpaulin
    gtk4
    gtk3
    atkmm
    xdotool
    # System tray dependencies
    libayatana-appindicator
    libappindicator-gtk3
    pkg-config
    # Wayland dependencies
    wayland
    wayland-protocols
    libxkbcommon
  ];

  languages.rust = {
    enable = true;
    channel = "stable";
    components = [
      "rustc"
      "cargo"
      "clippy"
      "rustfmt"
      "rust-analyzer"
    ];
  };
  env = {
    PKG_CONFIG_PATH = "${pkgs.libayatana-appindicator}/lib/pkgconfig:${pkgs.libappindicator-gtk3}/lib/pkgconfig";
  };
}
