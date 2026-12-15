#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "=== Installation des dépendances Magic Sand v2 (Ubuntu / Debian) ==="
echo ""
echo "[1/2] Installation de libfreenect, libusb et pkg-config..."
sudo apt-get update
sudo apt-get install -y \
    libfreenect-dev \
    libfreenect-bin \
    libusb-1.0-0-dev \
    pkg-config \
    libgtk-3-dev \
    libwebkit2gtk-4.1-dev

echo ""
echo "[2/2] Installation des règles udev et désactivation du module gspca_kinect..."
sudo cp "${SCRIPT_DIR}/51-kinect.rules" /etc/udev/rules.d/51-kinect.rules
echo "blacklist gspca_kinect" | sudo tee /etc/modprobe.d/blacklist-kinect.conf >/dev/null
sudo modprobe -r gspca_kinect 2>/dev/null || true
sudo udevadm control --reload-rules
sudo udevadm trigger --attr-match=idVendor=045e

echo ""
echo "Installation terminée ! Lancez : cargo run -p kinect-test"
