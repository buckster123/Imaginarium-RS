#!/usr/bin/env bash
# scripts/install-local.sh — Build embedded Studio+ & atomically sync Imaginarium-RS release binaries
#
# Usage:
#   ./scripts/install-local.sh --check          # Show SHA-256 alignment across target/release, ~/.local/bin, /usr/local/bin
#   ./scripts/install-local.sh [--skip-web]     # Build ui-web/dist + cargo --release & sync ~/.local/bin/
#   ./scripts/install-local.sh --system         # Also sync /usr/local/bin/ via sudo & restart imaginarium.service
#
# Safe whether invoked as `./scripts/install-local.sh --system` OR `sudo ./scripts/install-local.sh --system`:
# if invoked under `sudo`, npm/cargo builds and `~/.local/bin` sync automatically drop privileges to `$SUDO_USER`
# so user-scoped `rustup` toolchains resolve cleanly and `target/` never gets root-owned files.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHECK_ONLY=0
SKIP_WEB=0
INSTALL_SYSTEM=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --check)    CHECK_ONLY=1; shift ;;
        --skip-web) SKIP_WEB=1; shift ;;
        --system)   INSTALL_SYSTEM=1; shift ;;
        -h|--help)
            sed -n '2,11p' "${BASH_SOURCE[0]}"
            exit 0
            ;;
        *)
            echo "Unknown option: $1 (try --help)" >&2
            exit 2
            ;;
    esac
done

if [[ "${EUID}" -eq 0 && -n "${SUDO_USER:-}" && "${SUDO_USER}" != "root" ]]; then
    TARGET_USER="${SUDO_USER}"
    TARGET_HOME="$(getent passwd "${SUDO_USER}" | cut -d: -f6)"
    if [[ -z "${TARGET_HOME}" ]]; then
        TARGET_HOME="/home/${SUDO_USER}"
    fi
    run_as_user() {
        sudo -u "${TARGET_USER}" -H env PATH="${TARGET_HOME}/.cargo/bin:${TARGET_HOME}/.local/bin:${PATH}" "$@"
    }
    run_as_root() {
        "$@"
    }
else
    TARGET_USER="$(id -un)"
    TARGET_HOME="${HOME}"
    run_as_user() {
        "$@"
    }
    run_as_root() {
        sudo "$@"
    }
fi

BINS=("imaginarium" "imaginarium-mcp")

print_alignment() {
    echo "=== Imaginarium-RS Binary SHA-256 Alignment ==="
    for bin in "${BINS[@]}"; do
        local any=0
        for dir in "${REPO_ROOT}/target/release" "${TARGET_HOME}/.local/bin" "/usr/local/bin"; do
            local p="${dir}/${bin}"
            if [[ -f "${p}" ]]; then
                if [[ "${any}" -eq 0 ]]; then
                    echo "[${bin}]"
                    any=1
                fi
                printf "  %s  %s\n" "$(sha256sum "${p}" | awk '{print substr($1,1,16)}')" "${p}"
            fi
        done
    done
}

if [[ "${CHECK_ONLY}" -eq 1 ]]; then
    print_alignment
    exit 0
fi

if [[ "${SKIP_WEB}" -eq 0 ]]; then
    echo "Building embedded Studio+ UI (ui-web/dist) as ${TARGET_USER}..."
    (cd "${REPO_ROOT}/ui-web" && run_as_user npm run build)
fi

echo "Building release binaries (${BINS[*]}) as ${TARGET_USER}..."
run_as_user cargo build --manifest-path "${REPO_ROOT}/Cargo.toml" --release --locked -p imaginarium-cli -p imaginarium-mcp

run_as_user mkdir -p "${TARGET_HOME}/.local/bin"
for bin in "${BINS[@]}"; do
    src="${REPO_ROOT}/target/release/${bin}"
    dst="${TARGET_HOME}/.local/bin/${bin}"
    tmp="${dst}.new.$$"
    run_as_user install -m 0755 "${src}" "${tmp}"
    run_as_user mv -f "${tmp}" "${dst}"
done
echo "Synced ${BINS[*]} -> ${TARGET_HOME}/.local/bin/"

if [[ "${INSTALL_SYSTEM}" -eq 1 ]]; then
    echo "Syncing ${BINS[*]} -> /usr/local/bin/ (root)..."
    for bin in "${BINS[@]}"; do
        src="${REPO_ROOT}/target/release/${bin}"
        dst="/usr/local/bin/${bin}"
        tmp="${dst}.new.$$"
        run_as_root install -m 0755 "${src}" "${tmp}"
        run_as_root mv -f "${tmp}" "${dst}"
    done
    if systemctl is-active --quiet imaginarium.service; then
        echo "Restarting imaginarium.service..."
        run_as_root systemctl restart imaginarium.service
        systemctl is-active --quiet imaginarium.service
        echo "imaginarium.service is active."
    fi
fi

print_alignment
