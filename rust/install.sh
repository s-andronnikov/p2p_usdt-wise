#!/usr/bin/env bash
# Usage: ./install.sh [--no-start] | ./install.sh --uninstall
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_NAME=p2p-usdt-wise
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}/$BIN_NAME"
# Same file name as the Python variant's autostart, so only one of them starts on login.
AUTOSTART="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/p2p-tray.desktop"
RUNTIME_PKGS=(libgtk-3-0 libayatana-appindicator3-1)

stop_app() {
    pkill -x "$BIN_NAME" || true
    # The app refuses to start while the old process still holds its lock.
    for _ in $(seq 50); do pgrep -x "$BIN_NAME" >/dev/null || return 0; sleep 0.1; done
    pkill -9 -x "$BIN_NAME" || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
    stop_app
    rm -f "$BIN" "$AUTOSTART"
    echo "Removed $BIN and autostart."
    echo "History/settings kept: ~/.local/share/p2p-usdt-wise, ~/.config/p2p-usdt-wise"
    exit 0
fi

if command -v apt-get >/dev/null; then
    missing=()
    for p in "${RUNTIME_PKGS[@]}"; do
        dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p")
    done
    if ((${#missing[@]})); then
        echo "Installing: ${missing[*]}"
        sudo apt-get update
        sudo apt-get install -y "${missing[@]}"
    fi
fi

# Release tarball ships the binary next to this script; from the repo, build it.
if [[ -x "$DIR/$BIN_NAME" ]]; then
    SRC="$DIR/$BIN_NAME"
else
    "$DIR/build.sh"
    SRC="$DIR/target/release/$BIN_NAME"
fi

if command -v gnome-extensions >/dev/null; then
    ext=$(gnome-extensions list 2>/dev/null | grep -m1 -i appindicator || true)
    if [[ -n "$ext" ]]; then
        gnome-extensions enable "$ext" 2>/dev/null || true
    else
        echo "AppIndicator GNOME extension not listed yet: log out and back in, then re-run this script." >&2
    fi
fi

mkdir -p "$(dirname "$BIN")" "$(dirname "$AUTOSTART")"
stop_app
# Python variant would double the tray icon.
pkill -f "python3 .*p2p_tray.py" || true
install -m 755 "$SRC" "$BIN"
echo "Installed: $BIN"

cat > "$AUTOSTART" <<EOT
[Desktop Entry]
Type=Application
Name=USDT P2P Tray
Exec=$BIN
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=5
Terminal=false
EOT
echo "Autostart: $AUTOSTART"

if [[ "${1:-}" != "--no-start" ]]; then
    nohup "$BIN" >/dev/null 2>&1 &
    disown
    echo "Started."
fi
