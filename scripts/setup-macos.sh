#!/usr/bin/env bash
set -euo pipefail

echo "=== Installation des dépendances Magic Sand v2 (macOS) ==="
if ! command -v brew >/dev/null 2>&1; then
    echo "Erreur : Homebrew n'est pas installé (https://brew.sh)."
    exit 1
fi

brew install libfreenect libusb pkg-config

echo ""
echo "Installation terminée !"
echo "Vous pouvez maintenant lancer : cargo run -p kinect-test"
