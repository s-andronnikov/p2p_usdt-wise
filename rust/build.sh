#!/usr/bin/env bash
# Usage: ./build.sh   -> rust/target/release/p2p-usdt-wise
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

BUILD_PKGS=(build-essential pkg-config libgtk-3-dev libayatana-appindicator3-dev)

if command -v apt-get >/dev/null; then
    missing=()
    for p in "${BUILD_PKGS[@]}"; do
        dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p")
    done
    if ((${#missing[@]})); then
        echo "Installing build deps: ${missing[*]}"
        sudo apt-get update
        sudo apt-get install -y "${missing[@]}"
    fi
fi

if ! command -v cargo >/dev/null; then
    [[ -f "$HOME/.cargo/env" ]] && . "$HOME/.cargo/env"
fi
command -v cargo >/dev/null || {
    echo "cargo not found. Install Rust: https://rustup.rs  (curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh)" >&2
    exit 1
}

cargo build --release --locked
echo "Built: $(pwd)/target/release/p2p-usdt-wise"
