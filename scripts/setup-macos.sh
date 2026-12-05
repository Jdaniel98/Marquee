#!/usr/bin/env bash
# Sets up a Mac to build and run Marquee. Safe to run more than once.
#
# Apple silicon: Homebrew provides mpv and Node.
# Intel: Homebrew no longer ships prebuilt Intel packages (Tier 3 since
# September 2026), so mpv comes from MacPorts and Node from nodejs.org.
set -euo pipefail

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }
die() { printf '\n%s\n' "$*" >&2; exit 1; }

ARCH="$(uname -m)"

if ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Xcode Command Line Tools (follow the dialog, then re-run this script)"
  xcode-select --install
  exit 1
fi

# Package managers may be installed but not yet on PATH in this shell.
[ -x /opt/homebrew/bin/brew ] && eval "$(/opt/homebrew/bin/brew shellenv)"
[ -d /opt/local/bin ] && export PATH="/opt/local/bin:/opt/local/sbin:$PATH"

# ---------- mpv (libmpv) ----------

if [ "$ARCH" = "arm64" ]; then
  command -v brew >/dev/null 2>&1 || die 'Homebrew is required. Install it (it asks for your Mac password):

  /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"

Then run the "Next steps" lines it prints, open a new Terminal window,
and run ./scripts/setup-macos.sh again.'
  say "Installing mpv with Homebrew"
  brew list mpv >/dev/null 2>&1 || brew install mpv
else
  command -v port >/dev/null 2>&1 || die 'This is an Intel Mac, so Marquee uses MacPorts for mpv.

1. Download the MacPorts installer for your macOS version:
   https://www.macports.org/install.php
   (Apple menu > About This Mac shows your version.)
2. Open the .pkg and follow the steps.
3. Open a new Terminal window and run ./scripts/setup-macos.sh again.'
  if [ ! -e /opt/local/lib/libmpv.dylib ] && [ ! -e /opt/local/lib/libmpv.2.dylib ]; then
    say "Installing mpv with libmpv from MacPorts (asks for your password; mpv itself compiles, a few minutes)"
    sudo port selfupdate
    sudo port install mpv +libmpv
  fi
fi

# ---------- Rust ----------

if ! command -v rustup >/dev/null 2>&1; then
  say "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

# ---------- Node.js and pnpm ----------

NODE_DIR="$HOME/.local/node"
[ -x "$NODE_DIR/bin/node" ] && export PATH="$NODE_DIR/bin:$PATH"
node_major() { node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0; }

if [ "$(node_major)" -lt 22 ]; then
  if [ "$ARCH" = "arm64" ]; then
    say "Installing Node.js with Homebrew"
    brew install node
  else
    say "Installing Node.js 22 from nodejs.org into ~/.local/node"
    base="https://nodejs.org/dist/latest-v22.x"
    tmp="$(mktemp -d)"
    curl -fsSL "$base/SHASUMS256.txt" -o "$tmp/SHASUMS256.txt"
    file="$(grep -o 'node-v[0-9.]*-darwin-x64.tar.gz' "$tmp/SHASUMS256.txt" | head -1)"
    [ -n "$file" ] || die "Couldn't find the Node.js download. Install Node 22 from https://nodejs.org and re-run."
    curl -fsSL "$base/$file" -o "$tmp/$file"
    (cd "$tmp" && grep " $file\$" SHASUMS256.txt | shasum -a 256 -c -) || die "Node.js download failed its checksum."
    rm -rf "$NODE_DIR" && mkdir -p "$NODE_DIR"
    tar -xzf "$tmp/$file" -C "$NODE_DIR" --strip-components 1
    rm -rf "$tmp"
    export PATH="$NODE_DIR/bin:$PATH"
    if ! grep -q '.local/node/bin' "$HOME/.zprofile" 2>/dev/null; then
      echo 'export PATH="$HOME/.local/node/bin:$PATH"' >> "$HOME/.zprofile"
    fi
  fi
fi

if [ "$ARCH" != "arm64" ] && ! grep -q '/opt/local/bin' "$HOME/.zprofile" 2>/dev/null && [ -d /opt/local/bin ]; then
  echo 'export PATH="/opt/local/bin:/opt/local/sbin:$PATH"' >> "$HOME/.zprofile"
fi

if ! command -v pnpm >/dev/null 2>&1; then
  say "Installing pnpm"
  corepack enable pnpm 2>/dev/null || npm install -g pnpm
fi

say "Installing JavaScript dependencies"
pnpm install

say "Done. Open a new Terminal window, cd into Marquee, and run: pnpm dev"
echo "    The first run compiles the Rust code and takes several minutes."
echo "    MARQUEE_MPV_MODE=wid pnpm dev     # HDR experiment"
echo "    MARQUEE_MPV_MODE=window pnpm dev  # fallback: mpv in its own window"
