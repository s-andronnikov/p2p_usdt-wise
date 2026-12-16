#!/usr/bin/env bash
# Usage: ./install.sh [--no-start] | ./install.sh --uninstall
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$DIR/p2p_tray.py"
AUTOSTART="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/p2p-tray.desktop"
PKGS=(python3 python3-gi gir1.2-gtk-3.0 gir1.2-ayatanaappindicator3-0.1 gnome-shell-extension-appindicator)

if [[ "${1:-}" == "--uninstall" ]]; then
    pkill -f "python3 .*p2p_tray.py" || true
    rm -f "$AUTOSTART"
    echo "Removed autostart and stopped the app."
    echo "History/settings kept: ~/.local/share/p2p-usdt-wise, ~/.config/p2p-usdt-wise"
    exit 0
fi

command -v apt-get >/dev/null || { echo "apt-get not found: install the equivalents of: ${PKGS[*]}" >&2; exit 1; }

missing=()
for p in "${PKGS[@]}"; do
    dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p")
done
if ((${#missing[@]})); then
    echo "Installing: ${missing[*]}"
    sudo apt-get update
    sudo apt-get install -y "${missing[@]}"
fi

if command -v gnome-extensions >/dev/null; then
    ext=$(gnome-extensions list 2>/dev/null | grep -m1 -i appindicator || true)
    if [[ -n "$ext" ]]; then
        gnome-extensions enable "$ext" 2>/dev/null || true
    else
        echo "AppIndicator GNOME extension not listed yet: log out and back in, then re-run this script." >&2
    fi
fi

chmod +x "$APP"

mkdir -p "$(dirname "$AUTOSTART")"
cat > "$AUTOSTART" <<EOF
[Desktop Entry]
Type=Application
Name=USDT P2P Tray
Exec=/usr/bin/python3 $APP
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=5
Terminal=false
EOF
echo "Autostart: $AUTOSTART"

if [[ "${1:-}" != "--no-start" ]]; then
    pkill -f "python3 .*p2p_tray.py" || true
    nohup /usr/bin/python3 "$APP" >/dev/null 2>&1 &
    disown
    echo "Started."
fi
