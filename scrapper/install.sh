#!/usr/bin/env bash
# Build and install both halves of the scrapper, and register this folder as their data root:
#   - the `scrapper` command, to ~/.cargo/bin
#   - Scrapper.app, to /Applications, replacing the one there (SCRAPPER_APP_DIR to put it elsewhere)
#   - ~/.config/scrapper/config.json, a pointer to this folder, where the real config.json,
#     database and secrets live
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="${SCRAPPER_APP_DIR:-/Applications}"
APP="${APP_DIR}/Scrapper.app"

# Checked before the build, so there is no waiting only to be turned away.
if pgrep -f "^${APP}/Contents/MacOS/scrapper-desktop" >/dev/null; then
  echo "Scrapper is open. Quit it, then run this again." >&2
  exit 1
fi

echo "==> Installing scrapper from ${ROOT}"
cargo install --path "${ROOT}" --locked --force

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/scrapper"
mkdir -p "${CONFIG_DIR}"
printf '{\n  "root": "%s"\n}\n' "${ROOT}" > "${CONFIG_DIR}/config.json"
echo "==> Wrote ${CONFIG_DIR}/config.json (root → ${ROOT})"

echo "==> Building Scrapper.app"
"${ROOT}/desktop/packaging/bundle.sh"

# Copied beside the old app and then swapped, so a failed copy leaves the old one in place.
mkdir -p "${APP_DIR}"
NEW="${APP_DIR}/.Scrapper.app.new"
rm -rf "${NEW}"
ditto "${ROOT}/target/bundle/Scrapper.app" "${NEW}"
rm -rf "${APP}"
mv "${NEW}" "${APP}"
echo "==> Installed ${APP}"

if command -v scrapper >/dev/null 2>&1; then
  echo "==> Installed $(command -v scrapper)"
  echo "    Try it from anywhere:  open -a Scrapper · scrapper status"
else
  echo "==> Installed scrapper to ~/.cargo/bin. Put that folder on your PATH to use it from anywhere."
fi
