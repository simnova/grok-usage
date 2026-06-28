#!/usr/bin/env bash
#
# grok-usage one-line installer
#
# Run with:
#   curl -fsSL https://raw.githubusercontent.com/YOURNAME/grok-usage/main/install.sh | bash
#
# Or locally:
#   ./install.sh
#
# Installs the grok-usage binary to ~/.local/bin (add to your PATH).
# Prefers `cargo install` when Rust is available (gets the latest).
# Falls back to downloading prebuilt binary from GitHub Releases.

set -euo pipefail

REPO_SLUG="YOURNAME/grok-usage"   # <--- CHANGE THIS after you publish (e.g. "patrick/grok-usage")
INSTALL_DIR="${HOME}/.local/bin"
BINARY_NAME="grok-usage"

echo "🚀 Installing grok-usage..."

mkdir -p "$INSTALL_DIR"

# Prefer cargo (gives you the freshest build)
if command -v cargo >/dev/null 2>&1; then
  echo "✅ Rust/cargo detected. Installing via cargo..."
  cargo install --git "https://github.com/${REPO_SLUG}" --branch main --force --locked grok-usage 2>/dev/null || \
  cargo install --git "https://github.com/${REPO_SLUG}" --branch main --force grok-usage

  echo ""
  echo "✅ Installed via cargo!"
  echo "   Make sure cargo's bin dir is in your PATH:"
  echo "     export PATH=\"\$HOME/.cargo/bin:\$PATH\""
  echo ""
  echo "Test with:  grok-usage --help"
  exit 0
fi

echo "ℹ️  No cargo found — downloading prebuilt binary..."

OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m)

case "$OS-$ARCH" in
  darwin-arm64|darwin-aarch64) TARGET="aarch64-apple-darwin" ;;
  darwin-x86_64)               TARGET="x86_64-apple-darwin" ;;
  linux-x86_64)                TARGET="x86_64-unknown-linux-gnu" ;;
  linux-aarch64|linux-arm64)   TARGET="aarch64-unknown-linux-gnu" ;;
  *)
    echo "❌ Unsupported platform: $OS $ARCH"
    echo ""
    echo "Please install Rust (https://rustup.rs) and run:"
    echo "  cargo install --git https://github.com/${REPO_SLUG} --branch main"
    exit 1
    ;;
esac

# Try to fetch latest release tag
LATEST_TAG=$(curl -fsSL "https://api.github.com/repos/${REPO_SLUG}/releases/latest" 2>/dev/null | grep '"tag_name":' | sed -E 's/.*"([^"]+)".*/\1/' || echo "v0.1.0")

DOWNLOAD_URL="https://github.com/${REPO_SLUG}/releases/download/${LATEST_TAG}/${BINARY_NAME}-${TARGET}"

TMP_FILE=$(mktemp)
echo "⬇️  Downloading ${BINARY_NAME} for ${TARGET} (${LATEST_TAG}) ..."
if curl -fsSL -o "$TMP_FILE" "$DOWNLOAD_URL"; then
  chmod +x "$TMP_FILE"
  mv "$TMP_FILE" "${INSTALL_DIR}/${BINARY_NAME}"
  echo "✅ Installed to ${INSTALL_DIR}/${BINARY_NAME}"
else
  rm -f "$TMP_FILE"
  echo "❌ Download failed for ${TARGET}."
  echo "Fallback: install Rust and run:"
  echo "  cargo install --git https://github.com/${REPO_SLUG} --branch main"
  exit 1
fi

echo ""
echo "🎉 Done!"
echo ""
echo "Add to your PATH (if not already):"
echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
echo ""
echo "Verify:"
echo "  grok-usage --help"
echo ""
echo "Next step for full power:"
echo "  Install the grok-usage-optimizer skill (see README or docs/index.html)"
