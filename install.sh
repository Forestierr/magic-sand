#!/usr/bin/env bash
# Installation / désinstallation rapide en 1 ligne de Magic Sand v2 (macOS & Linux)
#
# Installer (dernière version, sans blocage Gatekeeper sur macOS) :
#   curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash
#
# Désinstaller proprement :
#   curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash -s -- --uninstall
set -euo pipefail

REPO="Forestierr/magic-sand"
ACTION="install"
VERSION="latest"
AUTO_LAUNCH=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --uninstall|uninstall)
            ACTION="uninstall"
            shift
            ;;
        --launch)
            AUTO_LAUNCH=1
            shift
            ;;
        --version)
            VERSION="${2:-latest}"
            shift 2
            ;;
        -h|--help)
            cat <<'EOF'
Magic Sand v2 — Installateur rapide (macOS & Linux)

Utilisation :
  install.sh                    Installe ou met à jour Magic Sand v2
  install.sh --launch           Installe puis ouvre Magic Sand immédiatement
  install.sh --version v2.1.0   Installe une version précise
  install.sh --uninstall        Désinstalle Magic Sand et ses réglages
EOF
            exit 0
            ;;
        *)
            echo "Option inconnue : $1" >&2
            exit 1
            ;;
    esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"

# Sur macOS, détecte un Mac Apple Silicon même si Terminal tourne sous Rosetta
if [[ "${OS}" == "Darwin" && "${ARCH}" == "x86_64" ]]; then
    if [[ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" == "1" ]]; then
        ARCH="arm64"
    fi
fi

download_url() {
    local asset="$1"
    if [[ "${VERSION}" == "latest" ]]; then
        echo "https://github.com/${REPO}/releases/latest/download/${asset}"
    else
        echo "https://github.com/${REPO}/releases/download/${VERSION}/${asset}"
    fi
}

uninstall_macos() {
    echo "=== Désinstallation de Magic Sand (macOS) ==="
    pkill -x "magic-sand" 2>/dev/null || true
    sleep 0.3

    local removed=0
    for app_path in "/Applications/Magic Sand.app" "${HOME}/Applications/Magic Sand.app"; do
        if [[ -d "${app_path}" ]]; then
            rm -rf "${app_path}"
            echo "  Supprimé : ${app_path}"
            removed=1
        fi
    done

    local cfg_dir="${HOME}/Library/Application Support/MagicSand"
    if [[ -d "${cfg_dir}" ]]; then
        rm -rf "${cfg_dir}"
        echo "  Supprimé : ${cfg_dir}"
        removed=1
    fi

    if [[ "${removed}" -eq 0 ]]; then
        echo "Magic Sand n'était pas installé sur ce Mac."
    else
        echo ""
        echo "Magic Sand a été complètement désinstallé."
    fi
}

TMP_DIR=""
MOUNT_DIR=""

cleanup() {
    if [[ -n "${MOUNT_DIR}" ]] && mount | grep -q "${MOUNT_DIR}" 2>/dev/null; then
        hdiutil detach "${MOUNT_DIR}" -quiet 2>/dev/null || hdiutil detach "${MOUNT_DIR}" -force -quiet 2>/dev/null || true
    fi
    if [[ -n "${TMP_DIR}" && -d "${TMP_DIR}" ]]; then
        rm -rf "${TMP_DIR}"
    fi
}
trap cleanup EXIT

install_macos() {
    local dmg_asset="Magic-Sand-v2-macos-${ARCH}.dmg"
    local url
    url="$(download_url "${dmg_asset}")"

    echo "=== Installation de Magic Sand v2 (macOS ${ARCH}) ==="
    echo ""

    # Ferme proprement une éventuelle ancienne instance avant mise à jour
    pkill -x "magic-sand" 2>/dev/null || true
    sleep 0.3

    TMP_DIR="$(mktemp -d)"
    MOUNT_DIR="${TMP_DIR}/mnt"
    local dmg_path="${TMP_DIR}/${dmg_asset}"
    mkdir -p "${MOUNT_DIR}"

    echo "[1/3] Téléchargement de ${dmg_asset}..."
    if ! curl -fL --progress-bar "${url}" -o "${dmg_path}"; then
        echo "" >&2
        echo "Erreur : impossible de télécharger ${url}" >&2
        echo "Vérifiez votre connexion Internet ou les versions publiées sur https://github.com/${REPO}/releases" >&2
        exit 1
    fi

    echo "[2/3] Extraction de Magic Sand.app..."
    hdiutil attach "${dmg_path}" -nobrowse -readonly -mountpoint "${MOUNT_DIR}" -quiet

    if [[ ! -d "${MOUNT_DIR}/Magic Sand.app" ]]; then
        echo "Erreur : Magic Sand.app introuvable dans l'image disque." >&2
        exit 1
    fi

    local target_dir="/Applications"
    if [[ ! -w "${target_dir}" ]]; then
        target_dir="${HOME}/Applications"
        mkdir -p "${target_dir}"
    fi
    local dest_app="${target_dir}/Magic Sand.app"

    echo "[3/3] Installation dans ${dest_app}..."
    rm -rf "${dest_app}"
    ditto "${MOUNT_DIR}/Magic Sand.app" "${dest_app}"

    # Retire toute quarantaine éventuelle afin d'ouvrir directement sans passer par les Réglages Système
    xattr -dr com.apple.quarantine "${dest_app}" 2>/dev/null || true

    echo ""
    echo "Installation terminée !"
    echo "  Application : ${dest_app}"
    echo "  Lancer      : ouvrez « Magic Sand » depuis Applications / Spotlight (ou tapez : open -a \"Magic Sand\")"
    echo "  Désinstaller: glissez « Magic Sand » à la Corbeille, ou relancez cette commande avec --uninstall"

    if [[ "${AUTO_LAUNCH}" -eq 1 ]]; then
        open "${dest_app}"
    fi
}

uninstall_linux() {
    echo "=== Désinstallation de Magic Sand (Linux) ==="
    pkill -x "magic-sand" 2>/dev/null || true
    rm -f "${HOME}/.local/bin/magic-sand"
    rm -f "${HOME}/.local/share/applications/magic-sand.desktop"
    rm -rf "${HOME}/.config/magic-sand"
    echo "Magic Sand a été désinstallé."
}

install_linux() {
    if [[ "${ARCH}" != "x86_64" ]]; then
        echo "Erreur : les paquets Linux précompilés sont fournis pour x86_64 (détecté : ${ARCH})." >&2
        exit 1
    fi

    local tgz_asset="magic-sand-v2-linux-x86_64.tar.gz"
    local url
    url="$(download_url "${tgz_asset}")"

    echo "=== Installation de Magic Sand v2 (Linux x86_64) ==="
    pkill -x "magic-sand" 2>/dev/null || true

    TMP_DIR="$(mktemp -d)"

    echo "[1/3] Téléchargement de ${tgz_asset}..."
    curl -fL --progress-bar "${url}" -o "${TMP_DIR}/${tgz_asset}"

    echo "[2/3] Extraction..."
    tar -xzf "${TMP_DIR}/${tgz_asset}" -C "${TMP_DIR}"
    local pkg_dir="${TMP_DIR}/magic-sand-v2-linux-x86_64"

    echo "[3/3] Installation dans ~/.local/bin/magic-sand..."
    mkdir -p "${HOME}/.local/bin" "${HOME}/.local/share/applications"
    install -m 755 "${pkg_dir}/magic-sand" "${HOME}/.local/bin/magic-sand"
    if [[ -f "${pkg_dir}/magic-sand.desktop" ]]; then
        sed "s|^Exec=.*|Exec=${HOME}/.local/bin/magic-sand|" "${pkg_dir}/magic-sand.desktop" \
            > "${HOME}/.local/share/applications/magic-sand.desktop"
    fi

    echo ""
    echo "Installation terminée !"
    echo "  Binaire : ${HOME}/.local/bin/magic-sand"
    echo "  Note    : assurez-vous que libfreenect et webkit2gtk-4.1 sont installés sur votre système."
}

case "${OS}" in
    Darwin)
        if [[ "${ACTION}" == "uninstall" ]]; then
            uninstall_macos
        else
            install_macos
        fi
        ;;
    Linux)
        if [[ "${ACTION}" == "uninstall" ]]; then
            uninstall_linux
        else
            install_linux
        fi
        ;;
    *)
        echo "Système non supporté par ce script : ${OS}" >&2
        echo "Téléchargez directement depuis : https://github.com/${REPO}/releases" >&2
        exit 1
        ;;
esac
