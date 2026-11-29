#!/usr/bin/env bash
set -euo pipefail

# Build Folio (folio-reader) as a native macOS .app bundle with its icon and
# install it into /Applications (or a custom destination via --dest).

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"

APP_DISPLAY_NAME="Folio"
APP_BUNDLE_NAME="${APP_DISPLAY_NAME}.app"
APP_BUNDLE_ID="com.yuxuetr.folio-reader"
DEST_DIR="/Applications"
BUILD_PROFILE="release"
OPEN_AFTER_INSTALL=0
SET_DEFAULT_EPUB=0

usage() {
  cat <<'EOF'
Usage: scripts/install-macos.sh [options]

Options:
  --dest <dir>     Target Applications directory (default: /Applications)
  --debug          Build debug bundle instead of release bundle
  --set-default    Register Folio as the default macOS app for .epub files
  --open           Launch Folio automatically after installation
  -h, --help       Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dest)
      [[ $# -ge 2 ]] || { echo "Error: --dest requires a directory path" >&2; exit 1; }
      DEST_DIR="$2"
      shift 2
      ;;
    --debug)
      BUILD_PROFILE="debug"
      shift
      ;;
    --set-default)
      SET_DEFAULT_EPUB=1
      shift
      ;;
    --open)
      OPEN_AFTER_INSTALL=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown option '$1'" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Error: this installer only supports macOS." >&2
  exit 1
fi

if ! command -v dx >/dev/null 2>&1; then
  echo "Error: 'dx' (Dioxus CLI) is required. Install with: cargo install dioxus-cli" >&2
  exit 1
fi

# Prevent Homebrew dynamic libraries from hijacking Apple ImageIO/AppKit during bundling.
unset LD_LIBRARY_PATH DYLD_LIBRARY_PATH DYLD_FALLBACK_LIBRARY_PATH

STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/folio-install.XXXXXX")"
cleanup() {
  rm -rf "${STAGE_DIR}"
}
trap cleanup EXIT

BUNDLE_ARGS=(bundle --platform desktop --package-types macos --out-dir "${STAGE_DIR}")
if [[ "${BUILD_PROFILE}" == "release" ]]; then
  BUNDLE_ARGS+=(--release)
fi

echo "==> Building ${APP_DISPLAY_NAME} (${BUILD_PROFILE}) macOS app bundle..."
(
  cd "${REPO_ROOT}"
  dx "${BUNDLE_ARGS[@]}"
)

BUILT_APP="$(find "${STAGE_DIR}" -maxdepth 2 -type d -name "*.app" | head -n 1)"
if [[ -z "${BUILT_APP}" || ! -d "${BUILT_APP}" ]]; then
  echo "Error: dx bundle did not produce a .app bundle in ${STAGE_DIR}" >&2
  exit 1
fi

PLIST="${BUILT_APP}/Contents/Info.plist"
PLIST_BUDDY="/usr/libexec/PlistBuddy"

plist_set() {
  local key="$1"
  local type="$2"
  local value="$3"
  "${PLIST_BUDDY}" -c "Delete :${key}" "${PLIST}" >/dev/null 2>&1 || true
  "${PLIST_BUDDY}" -c "Add :${key} ${type} ${value}" "${PLIST}"
}

if [[ -f "${PLIST}" && -x "${PLIST_BUDDY}" ]]; then
  echo "==> Polishing Info.plist metadata & EPUB document association..."
  plist_set "CFBundleDisplayName" "string" "${APP_DISPLAY_NAME}"
  plist_set "CFBundleName" "string" "${APP_DISPLAY_NAME}"
  plist_set "NSHighResolutionCapable" "bool" "true"

  # Register .epub file & Apple Books package association so Finder "Open With" and default-app work.
  "${PLIST_BUDDY}" -c "Delete :CFBundleDocumentTypes" "${PLIST}" >/dev/null 2>&1 || true
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes array" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0 dict" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeName string 'EPUB Document'" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeIconFile string FolioReader.icns" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeRole string Viewer" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:LSHandlerRank string Default" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeExtensions array" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeExtensions:0 string epub" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:CFBundleTypeExtensions:1 string EPUB" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:LSItemContentTypes array" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:LSItemContentTypes:0 string org.idpf.epub-container" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:0:LSItemContentTypes:1 string com.apple.ibooks.epub" "${PLIST}"

  # Register .pdf as an optional viewer ("Open With" -> Folio) without overriding system Preview default.
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1 dict" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeName string 'PDF Document'" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeIconFile string FolioReader.icns" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeRole string Viewer" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:LSHandlerRank string Alternate" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeExtensions array" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeExtensions:0 string pdf" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:CFBundleTypeExtensions:1 string PDF" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:LSItemContentTypes array" "${PLIST}"
  "${PLIST_BUDDY}" -c "Add :CFBundleDocumentTypes:1:LSItemContentTypes:0 string com.adobe.pdf" "${PLIST}"
fi

# Re-apply ad-hoc signature after Info.plist edits so macOS launches cleanly.
if command -v codesign >/dev/null 2>&1; then
  echo "==> Ad-hoc signing ${APP_BUNDLE_NAME}..."
  codesign --force --deep --sign - "${BUILT_APP}" >/dev/null
fi

TARGET_APP="${DEST_DIR%/}/${APP_BUNDLE_NAME}"
echo "==> Installing to ${TARGET_APP}..."

mkdir -p "${DEST_DIR}" 2>/dev/null || true
if [[ -d "${DEST_DIR}" && -w "${DEST_DIR}" ]]; then
  rm -rf "${TARGET_APP}"
  ditto "${BUILT_APP}" "${TARGET_APP}"
else
  sudo mkdir -p "${DEST_DIR}"
  sudo rm -rf "${TARGET_APP}"
  sudo ditto "${BUILT_APP}" "${TARGET_APP}"
fi

xattr -dr com.apple.quarantine "${TARGET_APP}" >/dev/null 2>&1 || true
touch "${TARGET_APP}"

LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ -x "${LSREGISTER}" ]]; then
  "${LSREGISTER}" -f "${TARGET_APP}" >/dev/null 2>&1 || true
fi

if [[ "${SET_DEFAULT_EPUB}" -eq 1 ]]; then
  echo "==> Setting ${APP_DISPLAY_NAME} (${APP_BUNDLE_ID}) as the default handler for .epub..."
  if command -v duti >/dev/null 2>&1; then
    duti -s "${APP_BUNDLE_ID}" org.idpf.epub-container all
    duti -s "${APP_BUNDLE_ID}" com.apple.ibooks.epub all
  elif command -v swift >/dev/null 2>&1; then
    swift -e "import CoreServices
let bundleId = \"${APP_BUNDLE_ID}\" as CFString
for uti in [\"org.idpf.epub-container\", \"com.apple.ibooks.epub\"] {
  let status = LSSetDefaultRoleHandlerForContentType(uti as CFString, .all, bundleId)
  if status != 0 {
    fputs(\"Warning: LSSetDefaultRoleHandlerForContentType failed for \\(uti): \\(status)\\n\", stderr)
  }
}"
  else
    echo "Warning: neither 'duti' nor 'swift' found; set default in Finder: Get Info -> Open with -> Folio -> Change All..." >&2
  fi
fi

echo "==> Installed ${APP_DISPLAY_NAME} successfully at: ${TARGET_APP}"
echo "    Launch via Spotlight (Folio) or: open \"${TARGET_APP}\""
if [[ "${SET_DEFAULT_EPUB}" -eq 0 ]]; then
  echo "    To set as default .epub reader: ./scripts/install-macos.sh --set-default"
  echo "    (or in Finder: Get Info on any .epub -> Open with -> Folio -> Change All...)"
fi

if [[ "${OPEN_AFTER_INSTALL}" -eq 1 ]]; then
  open "${TARGET_APP}"
fi
