# AGENTS.md

## Project Snapshot

- Frontend data source: static files generated into `public/`; do not assume a live runtime API.

## Core Commands

- Backend build + install (`scrapper` → `~/.cargo/bin`, Scrapper.app → `/Applications`, registers `~/.config/scrapper/config.json` data root): `cd scrapper && ./install.sh`
- Backend dev build / lint: `cd scrapper && cargo build && cargo clippy --workspace --all-targets`
- Run the macOS app from source: `cd scrapper && cargo run -p scrapper-desktop` (see `docs/backend/desktop-app.md`)
- Backend collection run (from anywhere once installed): `scrapper collection --resume` (or `cd scrapper && cargo run -- collection --resume`)
- Draft a Discogs submission for a record that isn't on Discogs yet: `cd discogs-sub && cargo run -- draft "Artist" "Title" -i` (see `docs/backend/discogs-sub.md`)
- After the scrapper adds artists (macOS only, commit the output): `pnpm run generate-artist-images` (new photos only; `-- --full` redoes all, `-- --only <slug>` one artist)
- Room and wall photos: the Codex originals live in `assets/`, and `scripts/process-release-rooms.py` / `scripts/process-artist-walls.py` turn them into `public/` (see `assets/README.md`)

## Universal Rules

- Update documentation whenever code changes land:
  - build or deployment changes: `docs/build-pipeline/`
  - frontend changes: `docs/frontend/`
  - backend changes: `docs/backend/`
  - API integration changes: `docs/api-integrations/`
- Preserve the static data contract between `scrapper/`, `public/`, and the frontend. Keep slugs, JSON shapes, and file paths aligned.
- For frontend images, always use helpers from `src/lib/image-utils.ts`. Never hardcode asset paths in components.
- Valid image sizes are `hi-res` and `medium` for album and artist artwork, plus `avatar` for artist avatars. Do not use `small`.
- Prefer updating existing docs instead of duplicating architecture or workflow detail in this file.

## Task Guides

- General architecture: [`docs/README.md`](./docs/README.md)
- Frontend: [`docs/frontend/README.md`](./docs/frontend/README.md)
- Frontend utilities, including image helpers: [`docs/frontend/utilities.md`](./docs/frontend/utilities.md)
- Backend: [`docs/backend/README.md`](./docs/backend/README.md)
- Data contracts and schemas: [`docs/data/README.md`](./docs/data/README.md)
- Build and deployment pipeline: [`docs/build-pipeline/README.md`](./docs/build-pipeline/README.md)
- API integrations: [`docs/api-integrations/README.md`](./docs/api-integrations/README.md)
- Development setup and troubleshooting: [`docs/development/README.md`](./docs/development/README.md)

## Notes

- Keep this root file short and move durable detail into the linked docs above.
