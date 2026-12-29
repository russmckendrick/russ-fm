#!/bin/sh
# Builds target/bundle/Scrapper.app, for this Mac only: it isn't signed with an identity or
# notarised. ../../install.sh runs this, then copies the app to the Applications folder.

set -eu
cd "$(dirname "$0")/../.."

cargo build --release --locked -p scrapper-desktop

app="target/bundle/Scrapper.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${CARGO_TARGET_DIR:-target}/release/scrapper-desktop" "$app/Contents/MacOS/"
cp desktop/packaging/AppIcon.icns "$app/Contents/Resources/"
cp desktop/packaging/Info.plist "$app/Contents/"

version="$(cargo pkgid -p scrapper-desktop | sed 's/.*[#@]//')"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null
# Apple silicon runs nothing without a signature, and an ad hoc one needs no account.
codesign --force --sign - "$app" 2> /dev/null || { echo "bundle: the app could not be signed" >&2; exit 1; }
echo "==> Built $PWD/$app, version $version"
