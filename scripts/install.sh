#!/usr/bin/env bash
# Installs this version over the old one, labels the launcher with it and reloads the KDE taskbar.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo install --path . --locked --force
sed -i "s/^Name=.*/Name=Photorust $version/" "$HOME/.local/share/applications/photorust.desktop"
kbuildsycoca6 >/dev/null 2>&1
systemctl --user restart plasma-plasmashell.service
echo "Installed Photorust $version"
