#!/usr/bin/env bash
# Gera dist/PedradaPlayer (Linux) a partir do play.py.
set -euo pipefail
cd "$(dirname "$0")"

python3 -m pip install -r requirements-build.txt
python3 -m PyInstaller --noconfirm --clean pedrada-player.spec

echo
echo "Pronto: $(pwd)/dist/PedradaPlayer"
