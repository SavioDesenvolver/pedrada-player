#!/usr/bin/env bash
# Gera o binário de release do Pedrada Player (Linux).
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

arch="$(uname -m)"
case "$arch" in
    x86_64 | amd64) arch="x86_64" ;;
    aarch64 | arm64) arch="aarch64" ;;
esac

asset="pedrada-player-linux-$arch"

cargo build --release -p pedrada-app
mkdir -p dist
cp target/release/pedrada-app "dist/$asset"
chmod +x "dist/$asset"

if command -v sha256sum >/dev/null 2>&1; then
    (cd dist && sha256sum "$asset" > "$asset.sha256")
else
    (cd dist && shasum -a 256 "$asset" > "$asset.sha256")
fi

echo
echo "Pronto: $(pwd)/dist/$asset"
echo "O atualizador usa o nome acima e o checksum $asset.sha256."
echo "Publique os dois arquivos na release do GitHub."
