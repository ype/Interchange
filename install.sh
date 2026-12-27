#!/bin/sh
# Install Interchange on Mac or Linux. Downloads the latest release, checks it
# against its published checksum, and puts one file in ~/.local/bin.
set -eu

url="${INTERCHANGE_URL:-https://github.com/ype/Interchange/releases/latest/download}"
dir="${INTERCHANGE_DIR:-$HOME/.local/bin}"

case "$(uname -s)" in
  Darwin) os=apple-darwin ;;
  Linux) os=unknown-linux-musl ;;
  *) echo "This script is for Mac and Linux. On Windows, use install.ps1." >&2; exit 1 ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) cpu=aarch64 ;;
  x86_64 | amd64) cpu=x86_64 ;;
  *) echo "There's no build for this processor: $(uname -m)" >&2; exit 1 ;;
esac
file="interchange-$cpu-$os.tar.gz"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL "$url/$file" -o "$tmp/$file"
curl -fsSL "$url/SHA256SUMS" -o "$tmp/SHA256SUMS"
cd "$tmp"
grep "  $file\$" SHA256SUMS > wanted || { echo "No checksum for $file, so nothing was installed." >&2; exit 1; }
if command -v sha256sum > /dev/null; then sum="sha256sum"; else sum="shasum -a 256"; fi
$sum -c wanted > /dev/null || { echo "The download doesn't match its checksum, so nothing was installed." >&2; exit 1; }
tar -xzf "$file"
mkdir -p "$dir"
mv interchange "$dir/interchange.new"
chmod 755 "$dir/interchange.new"
mv "$dir/interchange.new" "$dir/interchange"

echo "Installed $("$dir/interchange" --version) in $dir"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add it to your PATH: put this line in your shell's settings file, then open a new terminal."
     echo "  export PATH=\"$dir:\$PATH\"" ;;
esac
