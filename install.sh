#!/bin/sh
# Typo managed installer for macOS and Linux.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.sh | sh -s -- --version freepi-v0.1.17
#
# Installs an immutable `releases-v1` layout compatible with `typo update --self`:
#   $TYPO_INSTALL_ROOT/
#     managed-install.json
#     current-version
#     releases/<version>/bin/typo
#   $TYPO_BIN_DIR/typo   (launcher shim)
#
# Environment overrides:
#   TYPO_VERSION            Pin a semver or release tag (e.g. 0.1.17 or freepi-v0.1.17)
#   TYPO_INSTALL_ROOT       Managed root (default: $HOME/.local/share/typo)
#   TYPO_BIN_DIR            Directory for `typo` shim (default: $HOME/.local/bin)
#   TYPO_LIBC               Force Linux libc: gnu or musl
#   PI_LATEST_VERSION_URL   Override latest-release metadata URL
#   PI_INSTALLER_API_BASE   Override release asset base URL
set -eu

REPO="TheFreeIntelligenceCompany/typo"
DEFAULT_LATEST_URL="https://api.github.com/repos/${REPO}/releases/latest"
DEFAULT_DOWNLOAD_BASE="https://github.com/${REPO}/releases/download"

VERSION="${TYPO_VERSION:-}"
INSTALL_ROOT="${TYPO_INSTALL_ROOT:-${HOME}/.local/share/typo}"
BIN_DIR="${TYPO_BIN_DIR:-${HOME}/.local/bin}"
FORCE_LIBC="${TYPO_LIBC:-}"

usage() {
    cat <<'EOF'
Install Typo (standalone Rust coding-agent harness) with managed self-update support.

Usage:
  install.sh [--version <semver>] [--root <dir>] [--bin-dir <dir>] [--libc gnu|musl]

Options:
  --version <ref>     Install a specific version or release tag (default: latest)
  --root <dir>        Managed install root (default: ~/.local/share/typo)
  --bin-dir <dir>     Directory for the `typo` launcher shim (default: ~/.local/bin)
  --libc <gnu|musl>   Force Linux binary libc variant (default: auto-detect)
  -h, --help          Show this help
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            shift
            [ "$#" -gt 0 ] || { echo "Error: --version requires a value" >&2; exit 1; }
            VERSION="$1"
            ;;
        --root)
            shift
            [ "$#" -gt 0 ] || { echo "Error: --root requires a directory" >&2; exit 1; }
            INSTALL_ROOT="$1"
            ;;
        --bin-dir)
            shift
            [ "$#" -gt 0 ] || { echo "Error: --bin-dir requires a directory" >&2; exit 1; }
            BIN_DIR="$1"
            ;;
        --libc)
            shift
            [ "$#" -gt 0 ] || { echo "Error: --libc requires gnu or musl" >&2; exit 1; }
            FORCE_LIBC="$1"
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
    shift
done

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "Error: required command '$1' not found in PATH" >&2
        exit 1
    }
}

need_cmd curl
need_cmd tar

fetch_text() {
    curl -fsSL \
        --connect-timeout 10 \
        --max-time 60 \
        --retry 2 \
        -H "Accept: application/json" \
        -H "User-Agent: typo-installer/1" \
        "$1"
}

fetch_file() {
    curl -fsSL \
        --connect-timeout 10 \
        --max-time 300 \
        --retry 2 \
        -H "User-Agent: typo-installer/1" \
        -o "$2" \
        "$1"
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print tolower($1)}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print tolower($1)}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{print tolower($NF)}'
    else
        echo "Error: no SHA-256 tool found (need sha256sum, shasum, or openssl)" >&2
        exit 1
    fi
}

detect_target() {
    os="$(uname -s)"
    arch="$(uname -m)"
    case "$os" in
        Darwin)
            case "$arch" in
                arm64|aarch64) echo "aarch64-apple-darwin" ;;
                x86_64|amd64) echo "x86_64-apple-darwin" ;;
                *) echo "Error: unsupported macOS architecture '$arch'" >&2; exit 1 ;;
            esac
            ;;
        Linux)
            case "$arch" in
                x86_64|amd64) arch_rust="x86_64" ;;
                aarch64|arm64) arch_rust="aarch64" ;;
                *) echo "Error: unsupported Linux architecture '$arch'" >&2; exit 1 ;;
            esac
            if [ -n "$FORCE_LIBC" ]; then
                libc="$FORCE_LIBC"
            elif [ -f /etc/alpine-release ]; then
                libc="musl"
            elif command -v ldd >/dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; then
                libc="musl"
            else
                # The gnu builds need the glibc of the machine they are built on; the musl builds need none.
                case "$arch_rust" in x86_64) needs=35 ;; *) needs=39 ;; esac
                glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc 2\.\([0-9]*\).*/\1/p')"
                if [ "${glibc:-0}" -ge "$needs" ]; then libc="gnu"; else libc="musl"; fi
            fi
            case "$libc" in
                gnu|musl) echo "${arch_rust}-unknown-linux-${libc}" ;;
                *) echo "Error: invalid --libc '$libc' (expected gnu or musl)" >&2; exit 1 ;;
            esac
            ;;
        *)
            echo "Error: unsupported OS '$os'. On Windows, use install.ps1." >&2
            exit 1
            ;;
    esac
}

parse_latest_version() {
    json_file="$1"
    if command -v python3 >/dev/null 2>&1; then
        python3 - "$json_file" <<'PY'
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
v = data.get("tag_name") or data.get("version")
v = str(v or "").strip()
if not v:
    sys.exit("latest release response missing version/tag_name")
print(v)
PY
    elif command -v jq >/dev/null 2>&1; then
        jq -er '(.tag_name // .version) | strings | select(length > 0)' "$json_file"
    else
        # Pure POSIX fallback for simple GitHub/custom JSON payloads
        ver="$(sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$json_file" | head -n 1)"
        if [ -z "$ver" ]; then
            ver="$(sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$json_file" | head -n 1)"
        fi
        printf '%s\n' "$ver"
    fi
}

# Convert either supported release tag form to its validated semantic version.
# Bare semvers retain the legacy v<version> URL convention.
parse_release_ref() {
    release_ref="$1"
    case "$release_ref" in
        freepi-v*) RELEASE_PREFIX="freepi-v"; VERSION="${release_ref#freepi-v}"; FALLBACK_RELEASE_TAG="" ;;
        v*) RELEASE_PREFIX="v"; VERSION="${release_ref#v}"; FALLBACK_RELEASE_TAG="" ;;
        *) RELEASE_PREFIX="v"; VERSION="$release_ref"; FALLBACK_RELEASE_TAG="freepi-v${release_ref}" ;;
    esac
    case "$VERSION" in
        ''|*[!0-9A-Za-z.+-]*) echo "Error: invalid release version '$release_ref'" >&2; exit 1 ;;
    esac
    semver_pattern='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-((0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)(\.(0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*))*))?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'
    if ! printf '%s' "$VERSION" | LC_ALL=C grep -Eq "$semver_pattern"; then
        echo "Error: invalid semantic version in release reference '$release_ref'" >&2
        exit 1
    fi
    RELEASE_TAG="${RELEASE_PREFIX}${VERSION}"
}

# Print "<archive>\t<sha256>\t<strip_components>" for target from manifest file.
parse_manifest_entry() {
    manifest_file="$1"
    target="$2"
    if command -v python3 >/dev/null 2>&1; then
        python3 - "$manifest_file" "$target" <<'PY'
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
target = sys.argv[2]
if isinstance(data.get("artifacts"), dict):
    entry = data["artifacts"].get(target)
    if not isinstance(entry, dict):
        sys.exit(2)
else:
    if data.get("target") and data["target"] != target:
        sys.exit(2)
    entry = data
archive = str(entry.get("archive", "")).strip()
sha = str(entry.get("sha256", "")).strip().lower()
strip = int(entry.get("stripComponents", 1))
if not archive or len(sha) != 64:
    sys.exit(1)
print(f"{archive}\t{sha}\t{strip}")
PY
    elif command -v jq >/dev/null 2>&1; then
        jq -er --arg t "$target" '
            (if (.artifacts | type) == "object" then .artifacts[$t] else (if .target == $t or (.target | not) then . else empty end) end)
            | select(type == "object")
            | "\(.archive)\t\(.sha256 | ascii_downcase)\t\(.stripComponents // 1)"
        ' "$manifest_file"
    else
        # Pure POSIX fallback. manifest.json lists every target, so take only this one's part.
        if grep -q '"artifacts"' "$manifest_file"; then
            tr -d '\r\n' < "$manifest_file" \
                | sed -n "s/.*\"${target}\"[[:space:]]*:[[:space:]]*{\([^}]*\)}.*/\1/p" \
                | tr ',' '\n' > "${manifest_file}.entry"
            manifest_file="${manifest_file}.entry"
        fi
        archive="$(sed -n 's/.*"archive"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$manifest_file" | head -n 1)"
        sha="$(sed -n 's/.*"sha256"[[:space:]]*:[[:space:]]*"\([0-9a-fA-F]\{64\}\)".*/\1/p' "$manifest_file" | head -n 1 | tr 'A-F' 'a-f')"
        [ -n "$archive" ] && [ -n "$sha" ] || return 2
        printf '%s\t%s\t1\n' "$archive" "$sha"
    fi
}

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/typo-install.XXXXXX")"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

TARGET="$(detect_target)"

RELEASE_REF="$VERSION"
if [ -z "$RELEASE_REF" ]; then
    LATEST_URL="${PI_LATEST_VERSION_URL:-$DEFAULT_LATEST_URL}"
    fetch_text "$LATEST_URL" > "$TMP_DIR/latest.json"
    RELEASE_REF="$(parse_latest_version "$TMP_DIR/latest.json")"
    if [ -z "$RELEASE_REF" ]; then
        echo "Error: could not determine latest Typo version from $LATEST_URL" >&2
        exit 1
    fi
fi
parse_release_ref "$RELEASE_REF"

if [ -n "${PI_INSTALLER_API_BASE:-}" ]; then
    API_BASE="${PI_INSTALLER_API_BASE%/}"
    RELEASE_BASE="${API_BASE}/${VERSION}"
    FALLBACK_RELEASE_BASE=""
else
    RELEASE_BASE="${DEFAULT_DOWNLOAD_BASE}/${RELEASE_TAG}"
    FALLBACK_RELEASE_BASE=""
    if [ -n "$FALLBACK_RELEASE_TAG" ]; then
        FALLBACK_RELEASE_BASE="${DEFAULT_DOWNLOAD_BASE}/${FALLBACK_RELEASE_TAG}"
    fi
fi

echo "Installing typo v${VERSION} (${TARGET})..."

MANIFEST_FILE="$TMP_DIR/manifest.json"
RESOLVED_ENTRY=""
SELECTED_TARGET="$TARGET"

try_release_base() {
    candidate_base="$1"
    RESOLVED_ENTRY=""
    SELECTED_TARGET="$TARGET"
    CANDIDATE_MANIFEST_FOUND=0

    # Try aggregate manifest.json first (supports automatic Linux gnu -> musl fallback).
    if fetch_text "${candidate_base}/manifest.json" > "$MANIFEST_FILE" 2>/dev/null; then
        CANDIDATE_MANIFEST_FOUND=1
        if RESOLVED_ENTRY="$(parse_manifest_entry "$MANIFEST_FILE" "$TARGET" 2>/dev/null)"; then
            SELECTED_TARGET="$TARGET"
        elif [ -z "$FORCE_LIBC" ] && printf '%s' "$TARGET" | grep -q -- '-unknown-linux-gnu$'; then
            ALT_TARGET="$(printf '%s' "$TARGET" | sed 's/-gnu$/-musl/')"
            if RESOLVED_ENTRY="$(parse_manifest_entry "$MANIFEST_FILE" "$ALT_TARGET" 2>/dev/null)"; then
                SELECTED_TARGET="$ALT_TARGET"
            fi
        fi
    fi

    # Fall back to the per-target manifest at the same release URL.
    if [ -z "$RESOLVED_ENTRY" ]; then
        if fetch_text "${candidate_base}/typo-${VERSION}-${TARGET}.manifest.json" > "$MANIFEST_FILE" 2>/dev/null; then
            CANDIDATE_MANIFEST_FOUND=1
            if RESOLVED_ENTRY="$(parse_manifest_entry "$MANIFEST_FILE" "$TARGET")"; then
                SELECTED_TARGET="$TARGET"
            else
                return 1
            fi
        else
            return 1
        fi
    fi
    return 0
}

# An explicit tag stays exact. Bare versions try the legacy family before FreePi tags.
if try_release_base "$RELEASE_BASE"; then
    :
elif [ "$CANDIDATE_MANIFEST_FOUND" -eq 0 ] \
    && [ -n "$FALLBACK_RELEASE_BASE" ] \
    && try_release_base "$FALLBACK_RELEASE_BASE"; then
    RELEASE_BASE="$FALLBACK_RELEASE_BASE"
else
    if [ -n "$FALLBACK_RELEASE_BASE" ]; then
        echo "Error: no release manifest found for typo v${VERSION} (${TARGET}) at ${RELEASE_BASE} or ${FALLBACK_RELEASE_BASE}" >&2
    else
        echo "Error: no release manifest found for typo v${VERSION} (${TARGET}) at ${RELEASE_BASE}" >&2
    fi
    exit 1
fi

ARCHIVE_NAME="$(printf '%s' "$RESOLVED_ENTRY" | awk -F'\t' '{print $1}')"
EXPECTED_SHA="$(printf '%s' "$RESOLVED_ENTRY" | awk -F'\t' '{print $2}')"
STRIP_COMPONENTS="$(printf '%s' "$RESOLVED_ENTRY" | awk -F'\t' '{print $3}')"

case "$ARCHIVE_NAME" in
    http://*|https://*|file://*) ARCHIVE_URL="$ARCHIVE_NAME" ;;
    */*|*..*) echo "Error: unsafe archive path '$ARCHIVE_NAME' in manifest" >&2; exit 1 ;;
    *) ARCHIVE_URL="${RELEASE_BASE}/${ARCHIVE_NAME}" ;;
esac

ARCHIVE_PATH="$TMP_DIR/archive.tar.gz"
fetch_file "$ARCHIVE_URL" "$ARCHIVE_PATH"

ACTUAL_SHA="$(sha256_file "$ARCHIVE_PATH")"
if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
    echo "Error: SHA-256 verification failed for ${ARCHIVE_NAME}" >&2
    echo "  expected: ${EXPECTED_SHA}" >&2
    echo "  actual:   ${ACTUAL_SHA}" >&2
    exit 1
fi

PAYLOAD_DIR="$TMP_DIR/payload"
mkdir -p "$PAYLOAD_DIR"
tar -xzf "$ARCHIVE_PATH" -C "$PAYLOAD_DIR" --strip-components="$STRIP_COMPONENTS"

if [ -n "$(find "$PAYLOAD_DIR" -type l 2>/dev/null)" ]; then
    echo "Error: refusing to install archive containing symlinks" >&2
    exit 1
fi

BIN_PATH="$PAYLOAD_DIR/bin/typo"
if [ ! -f "$BIN_PATH" ]; then
    echo "Error: release archive does not contain bin/typo" >&2
    exit 1
fi
chmod 0755 "$BIN_PATH"

ACTUAL_VER="$("$BIN_PATH" --version | tr -d '\r\n')"
if [ "$ACTUAL_VER" != "$VERSION" ]; then
    echo "Error: installed binary reported version '${ACTUAL_VER}', expected '${VERSION}'" >&2
    exit 1
fi

mkdir -p "${INSTALL_ROOT}/releases" "${INSTALL_ROOT}/staging" "${BIN_DIR}"

# Resolve canonical install root path so launcher shim works regardless of cwd/symlinks
RESOLVED_ROOT="$(cd "$INSTALL_ROOT" && pwd -P)"
RELEASE_DEST="${RESOLVED_ROOT}/releases/${VERSION}"

# Replace an existing release directory for the same version cleanly
if [ -d "$RELEASE_DEST" ]; then
    rm -rf "$RELEASE_DEST"
fi
mv "$PAYLOAD_DIR" "$RELEASE_DEST"

# Write managed-install marker required by `typo update --self`
MARKER_TMP="${RESOLVED_ROOT}/managed-install.json.tmp.$$"
cat > "$MARKER_TMP" <<'EOF'
{
  "kind": "pi-managed-install",
  "schemaVersion": 1,
  "layout": "releases-v1"
}
EOF
mv "$MARKER_TMP" "${RESOLVED_ROOT}/managed-install.json"

# Atomically activate current-version pointer
CURRENT_TMP="${RESOLVED_ROOT}/current-version.tmp.$$"
printf '%s\n' "$VERSION" > "$CURRENT_TMP"
mv "$CURRENT_TMP" "${RESOLVED_ROOT}/current-version"

# Install launcher shim into BIN_DIR
SHIM_TMP="${BIN_DIR}/typo.tmp.$$"
cat > "$SHIM_TMP" <<EOF
#!/bin/sh
set -eu
ROOT="\${TYPO_INSTALL_ROOT:-${RESOLVED_ROOT}}"
VERSION="\$(tr -d '\r\n' < "\$ROOT/current-version")"
export PI_MANAGED_INSTALL_ROOT="\$ROOT"
export PI_PACKAGE_DIR="\$ROOT/releases/\$VERSION"
exec "\$ROOT/releases/\$VERSION/bin/typo" "\$@"
EOF
chmod 0755 "$SHIM_TMP"
mv "$SHIM_TMP" "${BIN_DIR}/typo"

echo "Installed typo v${VERSION} (${SELECTED_TARGET}) to ${RELEASE_DEST}"
echo "Launcher shim: ${BIN_DIR}/typo"
echo "Run 'typo update --self' anytime to upgrade."

case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "Add ${BIN_DIR} to your PATH:"
        echo "  export PATH=\"${BIN_DIR}:\$PATH\""
        ;;
esac
