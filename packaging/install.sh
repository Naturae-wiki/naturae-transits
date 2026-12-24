#!/bin/sh
# Installs the `naturae` command line from the GitHub releases of
# Naturae-wiki/naturae-downloads into ~/.local/bin (or $NATURAE_INSTALL_DIR).
#
#   curl -fsSL https://github.com/Naturae-wiki/naturae-downloads/releases/latest/download/install.sh | sh
#
# NATURAE_VERSION=cli-v0.1.0 picks a release; the default is the newest
# release whose tag starts with cli-v.
set -eu

repo="Naturae-wiki/naturae-downloads"
dir="${NATURAE_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)" in
  Linux) os=unknown-linux-gnu ;;
  Darwin) os=apple-darwin ;;
  *) echo "This script knows Linux and macOS. On Windows download the .zip from https://github.com/$repo/releases" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  arm64 | aarch64) arch=aarch64 ;;
  *) echo "No build for $(uname -m) yet." >&2; exit 1 ;;
esac
target="$arch-$os"

need() { command -v "$1" >/dev/null 2>&1 || { echo "This script needs $1." >&2; exit 1; }; }
need curl
need tar

tag="${NATURAE_VERSION:-}"
if [ -z "$tag" ]; then
  tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases?per_page=30" |
    grep -o '"tag_name": *"cli-v[^"]*"' | head -n 1 | sed 's/.*"\(cli-v[^"]*\)"/\1/')
  [ -n "$tag" ] || { echo "No release of the command line found." >&2; exit 1; }
fi

base="https://github.com/$repo/releases/download/$tag"
name="naturae-$target"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $name ($tag)..."
curl -fsSL -o "$tmp/$name.tar.gz" "$base/$name.tar.gz"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"

expected=$(grep " $name.tar.gz\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$name.tar.gz" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp/$name.tar.gz" | cut -d' ' -f1)
fi
[ -n "$expected" ] && [ "$expected" = "$actual" ] || { echo "The download does not match SHA256SUMS." >&2; exit 1; }

tar -C "$tmp" -xzf "$tmp/$name.tar.gz"
mkdir -p "$dir"
# Beside the old one, then renamed over it: a `naturae` that is running keeps
# its own file, and there is never half a program in its place.
new="$dir/.naturae.new.$$"
trap 'rm -rf "$tmp"; rm -f "$new"' EXIT
cp "$tmp/$name/naturae" "$new"
chmod 755 "$new"
if [ "$os" = apple-darwin ]; then
  # Not signed yet: let macOS run it.
  xattr -d com.apple.quarantine "$new" 2>/dev/null || true
fi
mv -f "$new" "$dir/naturae"

echo "Installed $dir/naturae ($("$dir/naturae" --version))."
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add $dir to your PATH, for example: echo 'export PATH=\"$dir:\$PATH\"' >> ~/.profile" ;;
esac
echo "Next: naturae link, then naturae work. Read the wiki: naturae search <words>."
