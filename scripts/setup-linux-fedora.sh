#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "=== Installation des dépendances Magic Sand v2 (Fedora) ==="
echo ""
echo "[1/3] Installation de libfreenect, libusb1 et outils de développement..."
sudo dnf install -y \
    libfreenect \
    libfreenect-devel \
    libusb1-devel \
    pkgconf-pkg-config \
    gtk3-devel \
    webkit2gtk4.1-devel

echo ""
echo "[2/3] Installation des règles udev et désactivation du module gspca_kinect..."
sudo cp "${SCRIPT_DIR}/51-kinect.rules" /etc/udev/rules.d/51-kinect.rules
echo "blacklist gspca_kinect" | sudo tee /etc/modprobe.d/blacklist-kinect.conf >/dev/null
sudo modprobe -r gspca_kinect 2>/dev/null || true
sudo udevadm control --reload-rules
sudo udevadm trigger --attr-match=idVendor=045e

echo ""
echo "[3/3] Vérification de pkg-config et de la Kinect..."
pkg-config --modversion libfreenect && echo "libfreenect OK"
if lsusb | grep -qi "045e:02ae\|045e:02bf"; then
    echo "Kinect détectée en USB !"
else
    echo "Attention : aucune Kinect détectée actuellement (vérifiez le câble USB et l'alim 12V)."
fi

echo ""
echo "Installation terminée !"
echo "Si la Kinect était déjà branchée, débranchez/rebranchez le câble USB si un souci de permissions apparaît."
echo "Vous pouvez maintenant lancer : cargo run -p kinect-test"
