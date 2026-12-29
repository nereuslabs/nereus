#!/bin/sh
# Install a GitHub release from an existing Nereus checkout.
# Run with: sh scripts/install.sh

set -e

REPO="nereuslabs/nereus"
FALLBACK_VERSION="v0.3.0"
DEST_DIR="${NEREUS_INSTALL_DIR:-$HOME/.local/bin}"

verify_release_archive() {
  checksum_path="$TMP_DIR/release.sha256"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --proto '=https' --proto-redir '=https' -o "$checksum_path" -- "$2" || return 1
  else
    wget -qO "$checksum_path" -- "$2" || return 1
  fi

  expected="$(LC_ALL=C awk -v archive="$3" '
    NR == 1 && NF == 2 && ($2 == archive || $2 == "*" archive) &&
        $1 ~ /^[0-9a-fA-F]+$/ && length($1) == 64 { digest = tolower($1) }
    END {
      if (NR != 1 || !digest) exit 1
      print digest
    }
  ' "$checksum_path")" || {
    echo "Error: Invalid release checksum record for $3." >&2
    return 1
  }

  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum < "$1")" || return 1
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 < "$1")" || return 1
  else
    echo "Error: Install sha256sum or shasum to verify the release archive." >&2
    return 1
  fi

  if [ "${actual%% *}" != "$expected" ]; then
    echo "Error: Release archive SHA-256 does not match for $3." >&2
    return 1
  fi
}

# ANSI Colors (disabled if stdout is not a TTY)
if [ -t 1 ]; then
  BOLD="\033[1m"
  GREEN="\033[32m"
  YELLOW="\033[33m"
  CYAN="\033[36m"
  RED="\033[31m"
  RESET="\033[0m"
else
  BOLD=""
  GREEN=""
  YELLOW=""
  CYAN=""
  RED=""
  RESET=""
fi

echo "${CYAN}${BOLD}🌊 Nereus terminal installer${RESET}"
echo "=================================================="

# 1. Detect Operating System
OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
case "$OS" in
  darwin)
    OS="darwin"
    ;;
  linux)
    OS="linux"
    ;;
  *)
    echo "${RED}Error: Unsupported operating system: ${OS}.${RESET}"
    echo "Nereus currently supports macOS and Linux via this shell installer."
    echo "See GitHub Releases for available binaries."
    exit 1
    ;;
esac

# 2. Detect CPU Architecture
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64)
    ARCH="x64"
    ;;
  arm64|aarch64)
    ARCH="arm64"
    ;;
  *)
    echo "${RED}Error: Unsupported CPU architecture: ${ARCH}.${RESET}"
    echo "Supported architectures: x64, arm64."
    exit 1
    ;;
esac

echo "Detected Platform: ${BOLD}${OS}-${ARCH}${RESET}"

# 3. Setup temporary workspace and trap cleanup
TMP_DIR="$(mktemp -d 2>/dev/null || mktemp -d -t 'nereus-install')"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

# 4. Handle Local Test / Override Mode
if [ -n "$NEREUS_LOCAL_BIN" ] && [ -f "$NEREUS_LOCAL_BIN" ]; then
  echo "Using local binary override: ${NEREUS_LOCAL_BIN}"
  mkdir -p "$DEST_DIR"
  cp "$NEREUS_LOCAL_BIN" "$DEST_DIR/nereus"
  chmod +x "$DEST_DIR/nereus"
  echo "${GREEN}✓ Installed local binary to ${DEST_DIR}/nereus${RESET}"
else
  # 5. Resolve Release Version
  if [ -n "$NEREUS_VERSION" ]; then
    TAG="$NEREUS_VERSION"
    # Ensure leading 'v' in tag
    case "$TAG" in
      v*) ;;
      *) TAG="v$TAG" ;;
    esac
  else
    # Fetch latest release tag from GitHub API
    echo "Resolving latest release from GitHub..."
    if command -v curl >/dev/null 2>&1; then
      TAG="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null | grep '"tag_name":' | sed -E 's/.*"([^"]+)".*/\1/' || true)"
    elif command -v wget >/dev/null 2>&1; then
      TAG="$(wget -qO- "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null | grep '"tag_name":' | sed -E 's/.*"([^"]+)".*/\1/' || true)"
    fi

    if [ -z "$TAG" ]; then
      TAG="$FALLBACK_VERSION"
      echo "${YELLOW}Notice: Could not resolve latest tag from GitHub API; falling back to ${TAG}.${RESET}"
    fi
  fi

  case "$TAG" in
    *[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._+-]*)
      echo "Error: Invalid release tag." >&2
      exit 1
      ;;
    v[0-9]*) ;;
    *)
      echo "Error: Invalid release tag." >&2
      exit 1
      ;;
  esac

  TARBALL="nereus-${TAG}-${OS}-${ARCH}.tar.gz"
  RELEASE_URL="https://github.com/${REPO}/releases/download/${TAG}/${TARBALL}"
  URL="${NEREUS_DOWNLOAD_URL:-$RELEASE_URL}"

  echo "Downloading ${BOLD}${TAG}${RESET} (${OS}-${ARCH})..."

  DOWNLOAD_SUCCESS=0
  if command -v curl >/dev/null 2>&1; then
    if curl -fsSL -o "$TMP_DIR/$TARBALL" -- "$URL" 2>/dev/null; then
      DOWNLOAD_SUCCESS=1
    fi
  elif command -v wget >/dev/null 2>&1; then
    if wget -qO "$TMP_DIR/$TARBALL" -- "$URL" 2>/dev/null; then
      DOWNLOAD_SUCCESS=1
    fi
  else
    echo "${RED}Error: Neither curl nor wget was found on your system.${RESET}"
    echo "Please install curl or wget to continue."
    exit 1
  fi

  if [ "$DOWNLOAD_SUCCESS" -ne 1 ]; then
    echo "${YELLOW}Warning: Prebuilt release archive could not be downloaded.${RESET}"

    # Check if a local workspace build exists to recover
    SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
    WORKSPACE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
    if [ -f "$WORKSPACE_DIR/target/release/nereus" ]; then
      echo "Found local release build at: $WORKSPACE_DIR/target/release/nereus"
      cp "$WORKSPACE_DIR/target/release/nereus" "$TMP_DIR/nereus"
    elif [ -f "$WORKSPACE_DIR/target/debug/nereus" ]; then
      echo "Found local debug build at: $WORKSPACE_DIR/target/debug/nereus"
      cp "$WORKSPACE_DIR/target/debug/nereus" "$TMP_DIR/nereus"
    else
      echo "${RED}Error: Failed to obtain Nereus binary.${RESET}"
      echo "You can build Nereus from source with:"
      echo "  cargo install --git https://github.com/${REPO}.git --tag ${TAG} nereus-cli"
      exit 1
    fi
  else
    if ! verify_release_archive "$TMP_DIR/$TARBALL" "${RELEASE_URL}.sha256" "$TARBALL"; then
      echo "Error: Could not verify the downloaded Nereus archive." >&2
      exit 1
    fi
    echo "Release SHA-256 verified. Extracting $TARBALL..."
    tar -xzf "$TMP_DIR/$TARBALL" -C "$TMP_DIR" nereus
  fi

  if [ ! -f "$TMP_DIR/nereus" ]; then
    echo "${RED}Error: nereus binary was not found after archive extraction.${RESET}"
    exit 1
  fi

  # 6. Copy binary to destination
  echo "Installing binary to ${DEST_DIR}..."
  mkdir -p "$DEST_DIR"
  cp "$TMP_DIR/nereus" "$DEST_DIR/nereus"
  chmod +x "$DEST_DIR/nereus"
fi

# 7. Report the installed path
echo ""
echo "${GREEN}${BOLD}✨ Nereus was successfully installed to:${RESET} ${DEST_DIR}/nereus"
echo ""

# Check if destination directory is in PATH
case ":$PATH:" in
  *":$DEST_DIR:"*)
    echo "${GREEN}✓ ${DEST_DIR} is already in your PATH.${RESET}"
    ;;
  *)
    echo "${YELLOW}⚠️  ${DEST_DIR} is NOT in your current PATH.${RESET}"
    printf '%s\n' "Run ${DEST_DIR}/nereus directly or add ${DEST_DIR} to PATH."
    ;;
esac

echo "Quick Start Commands:"
echo "  ${BOLD}nereus --help${RESET}          # Display command-line options"
echo "  ${BOLD}nereus --offline --demo${RESET} # Launch offline Socratic demo"
echo "  ${BOLD}nereus${RESET}                 # Launch interactive TUI cockpit"
echo ""
