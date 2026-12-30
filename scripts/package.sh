#!/usr/bin/env bash
# Build the window for the system this runs on, and pack it for a GitHub release, in dist/.
#
# Needs cargo-about, for the licences of what the program includes. The same script runs here and on GitHub
# (.github/workflows/app.yml). On Windows, bash is the one of Git.
set -euo pipefail
cd "$(dirname "$0")/.."

name="Glide Range Map"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
target="${CARGO_TARGET_DIR:-target}"
build=(cargo build --locked --release --bin glide-range-map-gui)
rm -rf dist
mkdir -p dist

# Put the licences in this folder.
add_licences() {
  cp LICENSE "$1/LICENSE.txt"
  cargo about generate --locked --fail about.hbs --output-file "$1/THIRD-PARTY-LICENSES.txt"
}

case "$(uname -s)" in
  Darwin)
    # One app for every Mac, with an Apple or an Intel processor.
    export MACOSX_DEPLOYMENT_TARGET=11.0
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
    "${build[@]}" --target aarch64-apple-darwin --target x86_64-apple-darwin
    app="dist/$name.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    lipo -create -output "$app/Contents/MacOS/glide-range-map" \
      "$target"/{aarch64,x86_64}-apple-darwin/release/glide-range-map-gui
    sips -s format icns assets/icon.png --out "$app/Contents/Resources/icon.icns" >/dev/null
    sed "s/VERSION/$version/" scripts/Info.plist >"$app/Contents/Info.plist"
    plutil -lint "$app/Contents/Info.plist"
    add_licences "$app/Contents/Resources"
    # Not Apple's approval, which takes a paid account, but a Mac with an Apple processor opens nothing unsigned.
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    ditto -c -k --keepParent "$app" "dist/glide-range-map-$version-macos.zip"
    ;;
  MINGW* | MSYS*)
    "${build[@]}"
    folder="dist/$name"
    mkdir "$folder"
    cp "$target/release/glide-range-map-gui.exe" "$folder/$name.exe"
    add_licences "$folder"
    (cd dist && 7z a -bso0 "glide-range-map-$version-windows.zip" "$name")
    ;;
  Linux)
    "${build[@]}"
    folder="dist/glide-range-map"
    mkdir "$folder"
    cp "$target/release/glide-range-map-gui" "$folder/glide-range-map"
    cp assets/icon.svg "$folder/glide-range-map.svg"
    add_licences "$folder"
    tar -czf "dist/glide-range-map-$version-linux.tar.gz" -C dist glide-range-map
    ;;
  *)
    echo "no download is made for $(uname -s)" >&2
    exit 1
    ;;
esac
ls -l dist
