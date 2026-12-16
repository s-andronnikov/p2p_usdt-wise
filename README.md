# p2p_usdt-wise

Tray app (Ubuntu GNOME, Wayland/X11) showing the cheapest Binance P2P offer to **buy USDT via Wise**.

- Tray shows only the price, e.g. `$1.014/USDT`.
- Dropdown: best offer details (merchant, completion rate, orders, limits, available, pay window) + 4 next offers, Refresh, History, Quit.
- Auto-refresh 1/5/10/15 min (default 1 min; menu → Settings, saved in `~/.config/p2p-usdt-wise/settings.json`) from Binance's public (unofficial) P2P API; no keys needed.

## History

Every successful refresh appends the cheapest price to `~/.local/share/p2p-usdt-wise/history.csv` (`ts,fiat,pay,price,merchant`; `ts` is local-time ISO 8601). Menu → **📈 History** opens a chart window: range presets (1 h / 6 h / 24 h / 7 d / 30 d / all) or **Custom…** (`YYYY-MM-DD [HH:MM]` from/to), hover for exact value, summary line with min/max/avg/last. Only rows matching the current `P2P_FIAT`/`P2P_PAY` are shown. The file is never pruned (~100 KB/day at 1 min); delete it to reset.

## Install

    git clone <repo> && cd p2p_usdt-wise   # or just copy the folder
    ./install.sh

The script (Ubuntu/Debian, needs `sudo` only if packages are missing):

1. installs `python3-gi`, `gir1.2-gtk-3.0`, `gir1.2-ayatanaappindicator3-0.1`, `gnome-shell-extension-appindicator` if absent;
2. enables the AppIndicator GNOME extension (if it was just installed, log out/in once and re-run);
3. writes `~/.config/autostart/p2p-tray.desktop` pointing at this folder (5 s delay);
4. (re)starts the app.

Options: `--no-start` (don't launch now), `--uninstall` (stop app, remove autostart; history and settings are kept). Re-run `./install.sh` after moving the folder.

## Requirements

- Python 3 with `gi` (PyGObject), GTK 3 and `AyatanaAppIndicator3` (`gir1.2-ayatanaappindicator3-0.1`)
- GNOME extension `ubuntu-appindicators` enabled (default on Ubuntu)

## Run

Autostarts on login after `./install.sh`. Manually:

    python3 p2p_tray.py

Restart after code changes: `pkill -f p2p_tray.py; nohup python3 p2p_tray.py >/dev/null 2>&1 &`

## Autostart

`install.sh` creates `~/.config/autostart/p2p-tray.desktop` (5 s delay so the tray extension is ready). Disable: `./install.sh --uninstall` or `rm ~/.config/autostart/p2p-tray.desktop`. If the folder moves, re-run `./install.sh`.

## Filters (request)

Only tradable ads, verified merchants only (`publisherType: merchant`), merchant country filter. Offers are sorted by price client-side.

| Env var | Default | Meaning |
|---|---|---|
| `P2P_FIAT` | `USD` | fiat currency |
| `P2P_PAY` | `Wise` | Binance pay-method identifier |
| `P2P_COUNTRY` | `UA` | country filter; empty = off |

Example: `P2P_FIAT=EUR P2P_COUNTRY= python3 p2p_tray.py`. For autostart with env vars, use `Exec=env P2P_FIAT=EUR /usr/bin/python3 ...`.

## Notes

- `icon.png` (green dot) is generated on start next to the script; GNOME does not render a tray item with only a 1x1 transparent icon.
- Menu is exported over D-Bus as plain text, so styling is limited to Unicode bold and emoji.
- Unofficial API: Binance may change it without notice.
