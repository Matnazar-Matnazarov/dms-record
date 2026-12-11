#!/usr/bin/env bash
# Builds the dms-record helper and installs it to ~/.local/bin. Safe to run again.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
command -v cargo >/dev/null || { echo "cargo not found: install rustup or the rust package" >&2; exit 1; }
cargo build --release --quiet --manifest-path "$here/helper/Cargo.toml"
install -Dm755 "$here/helper/target/release/dms-record" "$HOME/.local/bin/dms-record"
echo "installed ~/.local/bin/dms-record"
command -v wf-recorder >/dev/null || echo "note: wf-recorder is missing. On Arch: sudo pacman -S wf-recorder"
