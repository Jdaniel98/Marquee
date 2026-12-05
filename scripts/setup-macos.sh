#!/usr/bin/env bash
# Sets up a Mac to build and run Marquee. Safe to run more than once.
set -euo pipefail

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }

if ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Xcode Command Line Tools (follow the dialog, then re-run this script)"
  xcode-select --install
  exit 1
fi

if ! command -v brew >/dev/null 2>&1; then
  echo "Homebrew is required: https://brew.sh" >&2
  exit 1
fi

say "Installing mpv (provides libmpv)"
brew list mpv >/dev/null 2>&1 || brew install mpv

if ! command -v rustup >/dev/null 2>&1; then
  say "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

if ! command -v node >/dev/null 2>&1; then
  say "Installing Node.js"
  brew install node@22
fi

if ! command -v pnpm >/dev/null 2>&1; then
  say "Enabling pnpm"
  corepack enable pnpm
fi

say "Installing JavaScript dependencies"
pnpm install

say "Done. Start the spike with: pnpm dev"
echo "    MARQUEE_MPV_MODE=wid pnpm dev     # HDR experiment"
echo "    MARQUEE_MPV_MODE=window pnpm dev  # fallback: mpv in its own window"
