#!/bin/sh
# Builds the files install.sh downloads, into build/release/: Subtrans-macos-arm64.zip and its
# sha256. It builds what is on GitHub's main, so the commit in the app's menu exists there: run
# tools/publish-github.sh first. With --upload it also creates the GitHub release for the version in
# app/Cargo.toml (needs `gh auth login` once).
set -eu

REPO="zhecho/subtrans"
root=$(git rev-parse --show-toplevel)
src="$root/build/release-src"
out="$root/build/release"
zip="Subtrans-macos-arm64.zip"

if [ -d "$src/.git" ]; then
  git -C "$src" fetch --quiet origin main
  git -C "$src" reset --quiet --hard origin/main
else
  git clone --quiet "https://github.com/$REPO.git" "$src"
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$src/app/Cargo.toml" | head -1)
commit=$(git -C "$src" rev-parse HEAD)

# Leave this Mac's folders out of the binary, and support every macOS the app allows.
# llama.cpp asks at run time which macOS it is on; that check is in clang's runtime library, which
# rustc does not link by itself.
clang_rt="$(xcrun clang --print-runtime-dir)/libclang_rt.osx.a"
[ -f "$clang_rt" ] || { echo "error: $clang_rt not found" >&2; exit 1; }
export RUSTFLAGS="--remap-path-prefix=$src=subtrans --remap-path-prefix=$HOME=home -C link-arg=$clang_rt"
export CFLAGS="-ffile-prefix-map=$HOME=home" CXXFLAGS="-ffile-prefix-map=$HOME=home"
export MACOSX_DEPLOYMENT_TARGET=14.2
export CARGO_TARGET_DIR="$root/build/release-target"
(cd "$src/app" && cargo bundle --release --bin subtrans --format osx)

rm -rf "$out"
mkdir -p "$out"
app="$out/Subtrans.app"
ditto "$CARGO_TARGET_DIR/release/bundle/osx/Subtrans.app" "$app"
mkdir -p "$app/Contents/Resources"
cp "$src/LICENSE" "$app/Contents/Resources/LICENSE"
node "$root/tools/third-party-notices.mjs" "$src/app/Cargo.toml" > "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
codesign --force --sign - "$app"

bin="$app/Contents/MacOS/subtrans"
codesign --verify --deep --strict "$app"
[ "$(lipo -archs "$bin")" = "arm64" ] || { echo "error: not an arm64-only binary" >&2; exit 1; }
if otool -L "$bin" | tail -n +2 | grep -vE '^[[:space:]]+(/System/Library|/usr/lib)/'; then
  echo "error: links a library that other Macs do not have" >&2; exit 1
fi
if strings "$bin" | grep -F "$HOME"; then
  echo "error: this Mac's paths are in the binary" >&2; exit 1
fi

ditto -c -k --keepParent "$app" "$out/$zip"
(cd "$out" && shasum -a 256 "$zip" > "$zip.sha256")
echo "built $version from $commit: $out/$zip"

if [ "${1:-}" = "--upload" ]; then
  gh release create "v$version" "$out/$zip" "$out/$zip.sha256" --repo "$REPO" --target "$commit" \
    --title "Subtrans $version" --generate-notes
fi
