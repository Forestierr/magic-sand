#!/usr/bin/env bash
# Empaquette Magic Sand v2 pour Linux en une archive autonome (.tar.gz) avec lanceur bureau et règles udev.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
ARCH="$(uname -m)"
PKG_NAME="magic-sand-v2-linux-${ARCH}"
PKG_DIR="${DIST_DIR}/${PKG_NAME}"

echo "=== Empaquetage Linux (${ARCH}) — Magic Sand v2 ==="
cd "${ROOT_DIR}"

cargo build --release -p magic-sand-app

rm -rf "${PKG_DIR}" "${DIST_DIR}/${PKG_NAME}.tar.gz"
mkdir -p "${PKG_DIR}"

cp "${ROOT_DIR}/target/release/magic-sand" "${PKG_DIR}/magic-sand"
chmod +x "${PKG_DIR}/magic-sand"
cp "${ROOT_DIR}/scripts/51-kinect.rules" "${PKG_DIR}/51-kinect.rules"
cp "${ROOT_DIR}/docs/GUIDE_ENSEIGNANT.md" "${PKG_DIR}/GUIDE_ENSEIGNANT.md"
if [[ -f "${ROOT_DIR}/docs/Guide_Enseignant_Magic_Sand.pdf" ]]; then
    cp "${ROOT_DIR}/docs/Guide_Enseignant_Magic_Sand.pdf" "${PKG_DIR}/Guide_Enseignant_Magic_Sand.pdf"
fi
cp "${ROOT_DIR}/CREDITS.md" "${PKG_DIR}/CREDITS.md"
cp "${ROOT_DIR}/LICENSE" "${PKG_DIR}/LICENSE"

cat > "${PKG_DIR}/install-udev.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sudo cp "${DIR}/51-kinect.rules" /etc/udev/rules.d/51-kinect.rules
echo "blacklist gspca_kinect" | sudo tee /etc/modprobe.d/blacklist-kinect.conf >/dev/null
sudo modprobe -r gspca_kinect 2>/dev/null || true
sudo udevadm control --reload-rules
sudo udevadm trigger --attr-match=idVendor=045e
echo "Permissions Kinect installées ! Débranchez/rebranchez la Kinect puis lancez ./magic-sand"
EOF
chmod +x "${PKG_DIR}/install-udev.sh"

cat > "${PKG_DIR}/magic-sand.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Magic Sand v2
Comment=Bac à sable topographique en réalité augmentée (Kinect 360)
Exec=magic-sand
Terminal=false
Categories=Education;Science;
EOF

tar -C "${DIST_DIR}" -czf "${DIST_DIR}/${PKG_NAME}.tar.gz" "${PKG_NAME}"
echo "Terminé ! Archive Linux prête : ${DIST_DIR}/${PKG_NAME}.tar.gz"
