#!/usr/bin/env bash
# Gera rust/dist/pedrada-player (Linux) a partir do código Rust.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release -p pedrada-app
mkdir -p dist
cp target/release/pedrada-app dist/pedrada-player
chmod +x dist/pedrada-player

echo
echo "Pronto: $(pwd)/dist/pedrada-player"
