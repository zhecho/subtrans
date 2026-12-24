#!/bin/sh
# Installs Subtrans.app on this Mac, or updates it to the latest version:
#   curl -fsSL https://raw.githubusercontent.com/zhecho/subtrans/main/install.sh | sh
# Settings, models and cached translations are kept. SUBTRANS_APP_DIR installs to another folder.
set -eu

fail() { echo "error: $*" >&2; exit 1; }

# Right after the old copy closed, macOS can still refuse to open the new one (error -600): try again.
open_app() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if open "$1" 2>/dev/null; then return; fi
    sleep 1
  done
  echo "macOS did not open it; open $1 yourself."
}

# One function, called on the last line: a download that was cut off runs nothing.
main() {
  url="${SUBTRANS_URL:-https://github.com/zhecho/subtrans/releases/latest/download}"
  dir="${SUBTRANS_APP_DIR:-/Applications}"
  zip="Subtrans-macos-arm64.zip"
  app="$dir/Subtrans.app"

  [ "$(uname -s)" = "Darwin" ] || fail "Subtrans runs on macOS only"
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = "1" ] || fail "Subtrans needs a Mac with Apple Silicon (M1 or newer)"
  sw_vers -productVersion | awk -F. '{ exit !($1 > 14 || ($1 == 14 && $2 >= 2)) }' || fail "Subtrans needs macOS 14.2 or later"
  [ -d "$dir" ] && [ -w "$dir" ] || fail "cannot write to $dir. Use another folder: ... | SUBTRANS_APP_DIR=\"\$HOME/Applications\" sh"

  # Next to the app, so that swapping old and new is a rename.
  tmp=$(mktemp -d "$dir/.subtrans-install.XXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  trap 'exit 1' HUP INT TERM

  echo "Downloading Subtrans..."
  curl -fL --progress-bar -o "$tmp/$zip" "$url/$zip" || fail "download failed: $url/$zip"
  curl -fsSL -o "$tmp/$zip.sha256" "$url/$zip.sha256" || fail "download failed: $url/$zip.sha256"
  (cd "$tmp" && shasum -a 256 -c "$zip.sha256" >/dev/null 2>&1) || fail "the download is damaged (checksum mismatch); try again"
  ditto -x -k "$tmp/$zip" "$tmp/new"
  codesign --verify --deep --strict "$tmp/new/Subtrans.app" || fail "the downloaded app is damaged"

  running="^$app/Contents/MacOS/subtrans"
  if pgrep -f "$running" >/dev/null; then
    echo "Closing the running Subtrans..."
    pkill -TERM -f "$running" || true
    i=0
    while pgrep -f "$running" >/dev/null; do
      i=$((i + 1))
      [ "$i" -le 20 ] || fail "Subtrans is still running; quit it from its menu and try again"
      sleep 0.5
    done
  fi

  if [ -e "$app" ]; then mv "$app" "$tmp/old.app"; fi
  if ! mv "$tmp/new/Subtrans.app" "$app"; then
    if [ -e "$tmp/old.app" ]; then mv "$tmp/old.app" "$app"; fi
    fail "could not install to $app; the previous version was kept"
  fi

  echo "Installed $app"
  [ -n "${SUBTRANS_NO_OPEN:-}" ] || open_app "$app"
  echo "Look for \"Sub\" in the menu bar. The first start downloads the translation model (2.5 GB)."
  echo "Next, add Subtrans Link to Chrome:"
  echo "  https://chromewebstore.google.com/detail/subtrans-link/mpfkljfjciobecokeiaafiodfnlmmkkg"
}

main "$@"
