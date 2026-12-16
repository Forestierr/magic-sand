#!/usr/bin/env bash
# Empaquette Magic Sand v2 en une application macOS autonome (`Magic Sand.app` + `.dmg`)
# embarquant `libfreenect.dylib` et `libusb-1.0.dylib` (aucune installation requise pour l'enseignant).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
ARCH="$(uname -m)"
APP_NAME="Magic Sand"
APP_BUNDLE="${DIST_DIR}/${APP_NAME}.app"
DMG_NAME="Magic-Sand-v2-macos-${ARCH}.dmg"
DMG_PATH="${DIST_DIR}/${DMG_NAME}"

echo "=== Empaquetage macOS (${ARCH}) — Magic Sand v2 ==="

cd "${ROOT_DIR}"
echo "[1/5] Compilation release du binaire autonome..."
cargo build --release -p magic-sand-app

echo "[2/5] Création du bundle ${APP_NAME}.app..."
rm -rf "${APP_BUNDLE}" "${DMG_PATH}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" \
         "${APP_BUNDLE}/Contents/Frameworks" \
         "${APP_BUNDLE}/Contents/Resources"

cp "${ROOT_DIR}/target/release/magic-sand" "${APP_BUNDLE}/Contents/MacOS/magic-sand"
chmod +x "${APP_BUNDLE}/Contents/MacOS/magic-sand"

if [[ -f "${ROOT_DIR}/assets/branding/logo.png" ]] && command -v iconutil >/dev/null 2>&1; then
    ICONSET="$(mktemp -d)/AppIcon.iconset"
    mkdir -p "${ICONSET}"
    for sz in 16 32 64 128 256 512; do
        sips -z "${sz}" "${sz}" "${ROOT_DIR}/assets/branding/logo.png" --out "${ICONSET}/icon_${sz}x${sz}.png" >/dev/null
        sz2=$((sz * 2))
        sips -z "${sz2}" "${sz2}" "${ROOT_DIR}/assets/branding/logo.png" --out "${ICONSET}/icon_${sz}x${sz}@2x.png" >/dev/null
    done
    iconutil -c icns "${ICONSET}" -o "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"
    rm -rf "$(dirname "${ICONSET}")"
elif [[ -f "${ROOT_DIR}/assets/icons/icon.icns" ]]; then
    cp "${ROOT_DIR}/assets/icons/icon.icns" "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"
fi

CARGO_VERSION="$(grep -m1 '^version = "' "$ROOT_DIR/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
APP_VERSION="${APP_VERSION:-${CARGO_VERSION:-2.2.0}}"

cat > "${APP_BUNDLE}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Magic Sand</string>
    <key>CFBundleDisplayName</key>
    <string>Magic Sand</string>
    <key>CFBundleIdentifier</key>
    <string>org.magicsand.v2</string>
    <key>CFBundleVersion</key>
    <string>${APP_VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${APP_VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>magic-sand</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSAppTransportSecurity</key>
    <dict>
        <key>NSAllowsLocalNetworking</key>
        <true/>
    </dict>
    <key>NSCameraUsageDescription</key>
    <string>Magic Sand utilise la caméra Kinect Xbox 360 pour mesurer le relief du sable.</string>
</dict>
</plist>
EOF

echo "[3/5] Intégration et relocalisation de libfreenect et libusb dans Contents/Frameworks..."
BIN="${APP_BUNDLE}/Contents/MacOS/magic-sand"
FW="${APP_BUNDLE}/Contents/Frameworks"
BREW_LIB="$(brew --prefix 2>/dev/null || echo /opt/homebrew)/lib"

resolve_dylib() {
    local dep="$1"
    if [[ -f "${dep}" ]]; then
        echo "${dep}"
        return 0
    fi
    local base
    base="$(basename "${dep}")"
    for dir in "${BREW_LIB}" "/opt/homebrew/lib" "/usr/local/lib"; do
        if [[ -f "${dir}/${base}" ]]; then
            echo "${dir}/${base}"
            return 0
        fi
    done
    return 1
}

bundle_dylib() {
    local src_path="$1"
    local base_name
    base_name="$(basename "${src_path}")"
    if [[ ! -f "${FW}/${base_name}" ]]; then
        cp -L "${src_path}" "${FW}/${base_name}"
        chmod 755 "${FW}/${base_name}"
        install_name_tool -id "@executable_path/../Frameworks/${base_name}" "${FW}/${base_name}"
    fi
}

# Trouve les dylibs Homebrew / @rpath liées au binaire (freenect + usb)
for dep in $(otool -L "${BIN}" | awk 'NR>1 {print $1}' | grep -E "freenect|usb" || true); do
    if src="$(resolve_dylib "${dep}")"; then
        bundle_dylib "${src}"
        base_name="$(basename "${src}")"
        install_name_tool -change "${dep}" "@executable_path/../Frameworks/${base_name}" "${BIN}"
    fi
done

# Relocalise aussi les dépendances internes (ex. libfreenect -> libusb-1.0)
for fw_lib in "${FW}"/*.dylib; do
    [[ -f "${fw_lib}" ]] || continue
    for subdep in $(otool -L "${fw_lib}" | awk 'NR>1 {print $1}' | grep -E "freenect|usb" || true); do
        if [[ "${subdep}" != @executable_path/* ]]; then
            if src="$(resolve_dylib "${subdep}")"; then
                bundle_dylib "${src}"
                sub_base="$(basename "${src}")"
                install_name_tool -change "${subdep}" "@executable_path/../Frameworks/${sub_base}" "${fw_lib}"
            fi
        fi
    done
done

echo "Bibliothèques embarquées dans Contents/Frameworks :"
ls -lh "${FW}"
otool -L "${BIN}"

echo "[4/5] Signature ad-hoc du bundle (compatibilité Apple Silicon)..."
codesign --force --deep --sign - "${APP_BUNDLE}"

echo "[5/5] Création de l'image disque ${DMG_NAME}..."
STAGING="$(mktemp -d)"
cp -R "${APP_BUNDLE}" "${STAGING}/"
ln -s /Applications "${STAGING}/Applications"
if [[ -f "${ROOT_DIR}/docs/Guide_Enseignant_Magic_Sand.pdf" ]]; then
    cp "${ROOT_DIR}/docs/Guide_Enseignant_Magic_Sand.pdf" "${STAGING}/Guide Enseignant Magic Sand.pdf"
fi
hdiutil create -volname "${APP_NAME}" -srcfolder "${STAGING}" -ov -format UDZO "${DMG_PATH}"
rm -rf "${STAGING}"

echo ""
echo "Terminé ! Paquet macOS prêt : ${DMG_PATH}"
echo "Pour l'installer sur le Mac : ouvrir le .dmg, glisser « Magic Sand » dans Applications."
echo "Première ouverture (sans certificat Apple payant) : Clic droit -> Ouvrir."
