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

1. installs `python3-gi`, `gir1.2-gtk-3.0`, `gir1.2-ayatanaappindicator3-0.1` if absent;
2. enables the AppIndicator GNOME extension (if it was just installed, log out/in once and re-run);
3. writes `~/.config/autostart/p2p-tray.desktop` pointing at this folder (5 s delay);
4. (re)starts the app.

Options: `--no-start` (don't launch now), `--uninstall` (stop app, remove autostart; history and settings are kept). Re-run `./install.sh` after moving the folder.

## Rust variant

`rust/` is a native port with the same behaviour (menu, filters/env vars, history window) and the **same files**: `settings.json` and `history.csv` are shared with the Python version, so you can switch back and forth without losing history. Run only one at a time.

    cd rust
    ./build.sh      # apt build deps if missing + cargo build --release --locked
    ./install.sh    # runtime deps, build, install to ~/.local/bin/p2p-usdt-wise, autostart, start

- `build.sh` needs `build-essential pkg-config libgtk-3-dev libayatana-appindicator3-dev` (installed via `apt` if missing) and a Rust toolchain ([rustup](https://rustup.rs)). Output: `rust/target/release/p2p-usdt-wise` (~2.5 MB, stripped, LTO).
- `install.sh` writes the same `~/.config/autostart/p2p-tray.desktop` as the Python installer (so autostart points at whichever you installed last), stops a running Python/Rust instance first, and starts the new binary. `--no-start` skips launching; `--uninstall` removes the binary and autostart (history/settings kept).
- The tray icon is generated to `~/.cache/p2p-usdt-wise/icon.png`.
- Single instance: the app takes a lock on `$XDG_RUNTIME_DIR/p2p-usdt-wise.lock`; a second launch prints `p2p-usdt-wise is already running` and exits.
- Tests: `cd rust && cargo test` (CSV, money formatting, date parsing). `RENDER_OUT=/tmp/h.png cargo test -- --ignored` renders the history window to a PNG (needs a display).
- Releases: pushing a tag `vX.Y.Z` (must equal `rust/Cargo.toml` version) runs `.github/workflows/release.yml` on the `ubuntu-26.04` runner: tests, release build, and a GitHub Release with `p2p-usdt-wise-vX.Y.Z-ubuntu-26.04-x86_64.tar.gz` + `.sha256`. The tarball contains the binary and `install.sh`; run `./install.sh` from the unpacked folder to install the prebuilt binary with autostart (no Rust toolchain needed). Cut one with: bump `version` in `rust/Cargo.toml`, commit, `git tag vX.Y.Z && git push origin main vX.Y.Z`.
- Libraries: `gtk` 0.15 + `libayatana-appindicator` 0.2 (GTK3 bindings), `ureq` (HTTP, rustls), `chrono`, `serde_json`. The libayatana C library prints a deprecation warning to stderr; harmless.

## Android

`android/` is a plain-Java Android app (no AndroidX, minSdk 31, target 34): a home-screen widget showing only the current price (`$1.014`, red when below the threshold, grey when data is >15 min old) plus a notification when the cheapest offer drops below **1.010** (editable in the app; fires once per dip, re-arms when the price goes back above). Same Binance query as the desktop app (`USD`, `Wise`, `UA`).

- A foreground service (`specialUse`, silent min-priority notification that also shows the price) polls every 5 min via `AlarmManager.setAndAllowWhileIdle`; in deep Doze the alarm can slip. Restarts after boot/app update. Exempting the app from battery optimization makes it steadier.
- Build runs only on GitHub Actions (`.github/workflows/android.yml`): manual run (Actions → android → Run workflow) uploads the APK as an artifact; pushing tag `android-vX.Y.Z` (must equal `versionName` in `android/app/build.gradle`) also publishes a GitHub Release with the APK + `.sha256`.
- Install: open the APK (allow unknown sources), launch the app once (notification permission, starts the service), then add the **USDT Wise** widget.
- The APK is signed with `android/app/sideload.keystore` (password `android`, committed on purpose: it only gives a stable signature so updates install over each other; it is not a trust anchor).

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
