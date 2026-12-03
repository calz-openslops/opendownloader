#!/usr/bin/env bash
# Build release and install binary + launcher + icon into ~/.local
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/128x128/apps"

PIXMAP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/pixmaps"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR" "$PIXMAP_DIR"
install -m 0755 target/release/opendownloader "$BIN_DIR/opendownloader"
install -m 0644 opendownloader.desktop "$APP_DIR/opendownloader.desktop"
if [ -f icons/download.png ]; then
  install -m 0644 icons/download.png "$ICON_DIR/opendownloader.png"
  install -m 0644 icons/download.png "$PIXMAP_DIR/opendownloader.png"
elif [ -f browser-extension/icons/icon-128.png ]; then
  install -m 0644 browser-extension/icons/icon-128.png "$ICON_DIR/opendownloader.png"
  install -m 0644 browser-extension/icons/icon-128.png "$PIXMAP_DIR/opendownloader.png"
fi

# make sure ~/.local/bin is on PATH note
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "note: add $BIN_DIR to your PATH" ;;
esac

command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" || true
# refresh icon theme cache so Zorin/GNOME picks up our icon
if command -v gtk-update-icon-cache >/dev/null; then
  gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" 2>/dev/null || true
fi
echo "Installed. Run: opendownloader"
