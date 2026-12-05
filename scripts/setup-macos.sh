#!/usr/bin/env bash
# Sets up a Mac to build and run Marquee. Safe to run more than once.
set -euo pipefail

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }

if ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Xcode Command Line Tools (follow the dialog, then re-run this script)"
  xcode-select --install
  exit 1
fi

# Homebrew may be installed but not yet on PATH in this shell.
for brew in /opt/homebrew/bin/brew /usr/local/bin/brew; do
  if ! command -v brew >/dev/null 2>&1 && [ -x "$brew" ]; then
    eval "$("$brew" shellenv)"
  fi
done

if ! command -v brew >/dev/null 2>&1; then
  cat >&2 <<'MSG'
Homebrew is required. Install it (it asks for your Mac password):

  /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"

Then run the "Next steps" lines it prints, open a new Terminal window, and
run ./scripts/setup-macos.sh again.
MSG
  exit 1
fi

say "Installing mpv (provides libmpv)"
brew list mpv >/dev/null 2>&1 || brew install mpv

if ! command -v rustup >/dev/null 2>&1; then
  say "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

node_major() { node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0; }
if [ "$(node_major)" -lt 22 ]; then
  say "Installing Node.js"
  brew install node
fi

if ! command -v pnpm >/dev/null 2>&1; then
  say "Installing pnpm"
  corepack enable pnpm 2>/dev/null || npm install -g pnpm
fi

say "Installing JavaScript dependencies"
pnpm install

say "Done. Start Marquee with: pnpm dev"
echo "    The first run compiles the Rust code and takes a few minutes."
echo "    MARQUEE_MPV_MODE=wid pnpm dev     # HDR experiment"
echo "    MARQUEE_MPV_MODE=window pnpm dev  # fallback: mpv in its own window"
