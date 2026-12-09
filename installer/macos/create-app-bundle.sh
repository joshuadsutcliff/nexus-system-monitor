#!/usr/bin/env bash
# create-app-bundle.sh — Construct a macOS .app bundle from a Rust target release directory,
# then create a .dmg with drag-to-Applications layout and a portable .tar.gz.
#
# Usage:
#   bash installer/macos/create-app-bundle.sh [--stage-app-only | --package-from-stage] <rid> <version> [output-dir] [cli-binary-path] [release-bin-dir]
#
#   --stage-app-only     : construct and sign the .app in <output-dir>/stage-<rid>, then exit
#   --package-from-stage : build .dmg and .tar.gz from an existing staged .app (e.g. after notarizing/stapling it)
#   rid                  : osx-x64 or osx-arm64
#   version              : semver string, e.g. 0.8.0
#   output-dir           : directory for .dmg and .tar.gz (default: dist/)
#   cli-binary-path      : optional path to the published "nexus" CLI binary
#   release-bin-dir      : path to the Rust release directory containing nexus-monitor

set -euo pipefail

MODE="all"
POSITIONAL=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --stage-app-only)
      if [[ "${MODE}" != "all" ]]; then
        echo "Error: cannot combine --stage-app-only and --package-from-stage" >&2
        exit 1
      fi
      MODE="stage"
      shift
      ;;
    --package-from-stage)
      if [[ "${MODE}" != "all" ]]; then
        echo "Error: cannot combine --stage-app-only and --package-from-stage" >&2
        exit 1
      fi
      MODE="package"
      shift
      ;;
    *)
      POSITIONAL+=("$1")
      shift
      ;;
  esac
done

set -- "${POSITIONAL[@]}"

RID="${1:?Usage: $0 [--stage-app-only | --package-from-stage] <rid> <version> [output-dir] [cli-binary-path] [release-bin-dir]}"
VERSION="${2:?Version is required}"
OUTDIR="${3:-dist}"
CLI_BINARY="${4:-}"
RELEASE_DIR="${5:-}"

case "${RID}" in
  osx-arm64)
    OS_LABEL="MacOS-arm64"
    DEFAULT_RELEASE_DIR="target/aarch64-apple-darwin/release"
    ;;
  osx-x64)
    OS_LABEL="MacOS-Intel"
    DEFAULT_RELEASE_DIR="target/x86_64-apple-darwin/release"
    ;;
  *)
    echo "Error: unsupported RID '${RID}'"
    exit 1
    ;;
esac

if [[ -z "${RELEASE_DIR}" ]]; then
  if [[ -f "${DEFAULT_RELEASE_DIR}/nexus-monitor" ]]; then
    RELEASE_DIR="${DEFAULT_RELEASE_DIR}"
  else
    RELEASE_DIR="target/release"
  fi
fi

if [[ -z "${CLI_BINARY}" && -f "${RELEASE_DIR}/nexus" ]]; then
  CLI_BINARY="${RELEASE_DIR}/nexus"
fi

APP_NAME="NexusMonitor"
BUNDLE_NAME="Nexus System Monitor.app"

DMG_NAME="${APP_NAME}-${OS_LABEL}-${VERSION}.dmg"
DMG_PATH="${OUTDIR}/${DMG_NAME}"
TARBALL="${OUTDIR}/${APP_NAME}-${OS_LABEL}-Portable-${VERSION}.tar.gz"

STAGE_ROOT="${OUTDIR}/stage-${RID}"
APP_DEST="${STAGE_ROOT}/${BUNDLE_NAME}"

stage_app() {
  if [[ ! -f "${RELEASE_DIR}/nexus-monitor" ]]; then
    echo "Error: release binary not found at ${RELEASE_DIR}/nexus-monitor"
    exit 1
  fi

  mkdir -p "${OUTDIR}"
  rm -rf "${STAGE_ROOT}"
  mkdir -p "${APP_DEST}/Contents/MacOS"
  mkdir -p "${APP_DEST}/Contents/Resources/Skins"

  echo "→ Constructing ${BUNDLE_NAME} for ${RID} ..."
  cp "${RELEASE_DIR}/nexus-monitor" "${APP_DEST}/Contents/MacOS/nexus-monitor"
  chmod +x "${APP_DEST}/Contents/MacOS/nexus-monitor"
  ln -s "nexus-monitor" "${APP_DEST}/Contents/MacOS/NexusMonitor"

  if [[ -n "${CLI_BINARY}" && -f "${CLI_BINARY}" ]]; then
    cp "${CLI_BINARY}" "${APP_DEST}/Contents/MacOS/nexus"
    chmod +x "${APP_DEST}/Contents/MacOS/nexus"
  elif [[ -f "${RELEASE_DIR}/nexus" ]]; then
    cp "${RELEASE_DIR}/nexus" "${APP_DEST}/Contents/MacOS/nexus"
    chmod +x "${APP_DEST}/Contents/MacOS/nexus"
  fi

  cp "installer/macos/Info.plist" "${APP_DEST}/Contents/Info.plist"
  sed -i '' "s/VERSION_PLACEHOLDER/${VERSION}/g" "${APP_DEST}/Contents/Info.plist"

  cp "crates/nexus-ui/assets/nexus-icon.icns" "${APP_DEST}/Contents/Resources/AppIcon.icns"
  cp "crates/nexus-ui/assets/fonts/Michroma-Regular.ttf" "${APP_DEST}/Contents/Resources/Michroma-Regular.ttf"
  cp "crates/nexus-ui/assets/fonts/LED Dot-Matrix.ttf" "${APP_DEST}/Contents/Resources/LED Dot-Matrix.ttf"
  cp -R crates/nexus-ui/assets/skins/* "${APP_DEST}/Contents/Resources/Skins/"

  echo "→ Signing bundle ..."
  xattr -cr "${APP_DEST}" 2>/dev/null || true
  CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"
  if [[ "${REQUIRE_DEVELOPER_ID:-0}" == "1" && "${CODESIGN_IDENTITY}" == "-" ]]; then
    echo "::error::REQUIRE_DEVELOPER_ID=1 but CODESIGN_IDENTITY is unset; refusing ad-hoc signing" >&2
    exit 1
  fi
  # Inside-out signing, no --deep. Every nested Mach-O is signed on its own
  # first (the helper CLI in Contents/MacOS), then the .app itself, which
  # signs CFBundleExecutable (nexus-monitor) and seals the bundle. No
  # entitlements: the app is native Rust with no JIT and loads only system
  # libraries, so the hardened runtime needs no exceptions.
  MAIN_EXE="${APP_DEST}/Contents/MacOS/nexus-monitor"
  if [[ "${CODESIGN_IDENTITY}" != "-" ]]; then
    SIGN_ARGS=(--force --sign "${CODESIGN_IDENTITY}" --timestamp --options runtime)
  else
    SIGN_ARGS=(--force --sign - --timestamp=none)
  fi
  for bin in "${APP_DEST}/Contents/MacOS/"*; do
    if [[ -f "${bin}" && ! -L "${bin}" && "${bin}" != "${MAIN_EXE}" ]]; then
      codesign "${SIGN_ARGS[@]}" "${bin}"
    fi
  done
  codesign "${SIGN_ARGS[@]}" "${APP_DEST}"
  codesign --verify --strict --verbose=2 "${APP_DEST}"
  echo "  ✓ Signed: ${APP_DEST}"
}

package_from_stage() {
  if [[ ! -d "${APP_DEST}" ]]; then
    echo "Error: staged app not found at ${APP_DEST}" >&2
    exit 1
  fi

  mkdir -p "${OUTDIR}"
  echo "→ Creating ${DMG_PATH} ..."
  rm -f "${DMG_PATH}"

  DMG_STAGING="${STAGE_ROOT}/dmg-staging"
  rm -rf "${DMG_STAGING}"
  mkdir -p "${DMG_STAGING}"
  ditto "${APP_DEST}" "${DMG_STAGING}/${BUNDLE_NAME}"

  if [[ -x "${APP_DEST}/Contents/MacOS/nexus" ]]; then
    ln -s "${BUNDLE_NAME}/Contents/MacOS/nexus" "${DMG_STAGING}/nexus"
    cat > "${DMG_STAGING}/INSTALL-CLI.txt" << 'EOF'
Nexus System Monitor — CLI installation
========================================

This disk image includes the "nexus" command-line tool alongside the app.

To install it on your PATH, open Terminal, cd into this mounted volume,
and run:

    sudo mkdir -p /usr/local/bin && sudo cp nexus /usr/local/bin/nexus

Then verify it is available:

    nexus --version
EOF
  fi

  if command -v create-dmg >/dev/null 2>&1; then
    create-dmg \
      --volname "Nexus System Monitor ${VERSION}" \
      --volicon "crates/nexus-ui/assets/nexus-icon.icns" \
      --window-pos 200 120 \
      --window-size 580 380 \
      --icon-size 100 \
      --icon "${BUNDLE_NAME}" 145 190 \
      --hide-extension "${BUNDLE_NAME}" \
      --app-drop-link 430 190 \
      "${DMG_PATH}" \
      "${DMG_STAGING}" || hdiutil create -volname "Nexus System Monitor ${VERSION}" -srcfolder "${DMG_STAGING}" -ov -format UDZO "${DMG_PATH}"
  else
    ln -s /Applications "${DMG_STAGING}/Applications"
    hdiutil create -volname "Nexus System Monitor ${VERSION}" -srcfolder "${DMG_STAGING}" -ov -format UDZO "${DMG_PATH}"
  fi

  echo "  ✓ DMG created: ${DMG_PATH}"

  echo "→ Creating ${TARBALL} ..."
  COPYFILE_DISABLE=1 tar -czf "${TARBALL}" -C "${STAGE_ROOT}" "${BUNDLE_NAME}"
  echo "  ✓ Portable archive: ${TARBALL}"

  rm -rf "${STAGE_ROOT}"
}

case "${MODE}" in
  stage)
    stage_app
    ;;
  package)
    package_from_stage
    ;;
  all)
    stage_app
    package_from_stage
    ;;
esac
