# Build Pipeline Documentation

This section covers the build process, asset generation, and deployment pipeline.

## Quick Links

| Document | Description |
|----------|-------------|
| [Asset Processing](./asset-processing.md) | Image processing, colors, OG images |
| [Deployment](./deployment.md) | CI/CD, R2 sync, Cloudflare Workers |

## Build Overview

```mermaid
flowchart LR
    subgraph Source["Source"]
        TS[TypeScript]
        JSON[JSON Data]
        Images[Hi-Res Images]
    end

    subgraph Build["Build Process"]
        Sitemap[Generate Sitemap]
        TSC[TypeScript Check]
        Vite[Vite Build]
        Process[Process Images]
        Colors[Generate Colors]
        OG[Generate OG]
    end

    subgraph Output["Output"]
        Dist[dist/]
        R2[Cloudflare R2]
        Workers[CF Workers]
    end

    JSON --> Sitemap
    Sitemap --> Vite
    TS --> TSC
    TSC --> Vite
    Vite --> Dist

    Images --> Process
    Process --> Colors
    Colors --> OG

    Dist --> Workers
    Process --> R2
    OG --> R2
```

## Build Commands

Runtime requirement: Node.js 22.19.0 or newer with pnpm 10.

### Development

```bash
# Start dev server with hot reload
pnpm run dev

# Type checking (watch mode)
pnpm exec tsc -b --watch
```

### Production Build

```bash
# Full production build
pnpm run build

# Build steps:
# 1. rm -rf dist
# 2. generate-sitemap (write public/sitemap.xml from collection data)
# 3. typecheck (tsc -b, see below)
# 4. vite build (bundle)
# 5. process-images (resize)
# 6. generate-colors (album-colors.json + album-swatches.json)
# 7. generate-explore (the /explore graph and atlases into public/explore/)
# 8. build:wrapped (year data; its story links read the explore graph)
# 8b. generate-stats (public/stats/stats.json for /stats, from the album and artist JSON)
# 9. generate-sitemap (refresh sitemap.xml in public/ and dist/)
# 10. generate-og (social images)
# 10b. generate-og-sections (TV and genre cards into public/og/)
# 11. cp dist/og-image.png public/og-image.png (for worker build)
```

### Type Checking

```bash
pnpm run typecheck   # tsc -b
```

The root `tsconfig.json` is a solution file: `"files": []` plus project
references to `tsconfig.app.json` (everything in `src/`, tests included) and
`tsconfig.node.json` (`vite.config.ts`). A bare `tsc --noEmit` against it
checks nothing and always passes, so `build`, `build:fast` and CI all call
`pnpm run typecheck`, which is `tsc -b` and builds both references. Both
configs set `noEmit`, so `-b` writes no JavaScript. It takes about four
seconds.

Not covered: the `tsx` scripts in `scripts/` (no tsconfig includes them) and
`scrapper/web/` (its own project, `pnpm --dir scrapper/web typecheck`).

### Fast Build (Skip Assets)

```bash
# Build without image processing
pnpm run build:fast
```

### Worker Build

```bash
# Optimized build for Cloudflare Workers
pnpm run build:worker
# - Excludes album/artist images from bundle (served from R2)
# - Copies JSON files to dist-worker
# - Includes og-image.png (from cache or public/)
# - Smaller deployment size (~300MB vs ~2GB)
```

## Build Scripts

| Script | Description |
|--------|-------------|
| `dev` | Start Vite dev server |
| `build` | Full production build |
| `build:fast` | Build without assets |
| `typecheck` | `tsc -b`: type check `src/` and `vite.config.ts` through the project references (run by `build`, `build:fast` and CI) |
| `build:worker` | Worker-optimized build |
| `build:sync` | Build + sync to R2 |
| `build:sync:dry` | Preview R2 sync |
| `generate-sitemap` | Generate `public/sitemap.xml` from static data (its static routes include `/browse`, `/labels`, `/decades`, `/countries` and `/coloured-vinyl`); also refreshes `dist/sitemap.xml` when `dist/` exists. Decade pages come from `year_original` (falling back to `date_release_year`). Reads `public/tv.json` too, adding `/tv/artist/<slug>` for every artist with a TV channel (the same rules as `artistChannel()` in `src/lib/tv.ts`, repeated in the script; keep them in step) |
| `process-images` | Resize images |
| `generate-colors` | Extract sleeve palettes (`album-colors.json`) and swatches (`album-swatches.json`); `--force` redoes every album, `--only <slug>` redoes one |
| `generate-artist-images` | Artist photo placement and colour notes (`public/artist/<slug>/<slug>-image.json`); macOS only (Apple Vision, needs the Xcode Command Line Tools), run locally after the scrapper adds artist photos and commit, not part of `build`; by default only artists without a file yet, `--full` redoes all, `--only <slug>` redoes one. See [asset-processing.md](./asset-processing.md#artist-image-notes) |
| `generate-og` | Create OG images |
| `generate-og-sections` | TV and genre OG cards into `public/og/` (see [asset-processing](./asset-processing.md#tv-and-genre-cards)) |
| `generate-explore` | The /explore graph (`public/explore/explore.json`) and its 64px sleeve and avatar atlases (`sleeves-N.webp`, `avatars.webp`), from `collection.json`, `album-colors.json`, `tv.json` and the album and artist JSON (Discogs members, groups and aliases, guests on tracks, release `credits`). Gitignored like `public/og/`: CI makes it after `process-images` so the atlases read the cached medium and avatar sizes. `--no-atlas` skips the images; `--public <dir>` / `--out <dir>` read and write elsewhere. Shape: [schemas.md](../data/schemas.md#explore-json) |
| `build:wrapped` | Year files in `public/wrapped/` (`wrapped-YYYY.json`, `wrapped-ytd.json`), written without indentation: the headline numbers and the `story` block that both /wrapped views draw. Reads the album and artist JSON and `public/explore/explore.json`, so run `generate-explore` first. Shape: [schemas.md](../data/schemas.md#wrappedjson) |
| `generate-stats` | `public/stats/stats.json` for /stats (`scripts/lib/stats-data.ts`): counted from `collection.json`, every album and artist JSON, `album-colors.json` and the explore graph (home countries; without it, TheAudioDB's). Run after `generate-colors` and `generate-explore`. ~1 MB, ~260 KB gzipped. Also writes `public/stats/facts.json`, the shelf facts alone (~5 KB), for the home page. Shape: [schemas.md](../data/schemas.md#statsjson) |
| `preview` | Preview production build |
| `deploy` | Deploy to Cloudflare |

## Vite Configuration

```typescript
// vite.config.ts
export default defineConfig({
  plugins: [
    react(),
    imageProcessingMiddleware()  // Dev image resizing
  ],

  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src')
    }
  },

  build: {
    outDir: 'dist',
    rollupOptions: {
      output: {
        manualChunks: {
          'react-vendor': ['react', 'react-dom', 'react-router-dom'],
          'ui-vendor': ['@radix-ui/react-*'],
          'animation-vendor': ['framer-motion'],
          'chart-vendor': ['recharts'],
          'utils-vendor': ['fuse.js', 'clsx', 'tailwind-merge']
        }
      }
    },
    minify: 'terser',
    terserOptions: {
      compress: {
        drop_console: true,
        drop_debugger: true
      }
    },
    cssCodeSplit: true
  },

  server: {
    fs: { strict: false }
  }
});
```

### Image Processing Middleware

In development, images are processed on-demand:

```typescript
// Intercepts medium/avatar requests
// Processes from hi-res source
// Serves from memory (no file writes)
// Returns 404 if source missing
```

## Asset Pipeline

```mermaid
flowchart TB
    subgraph Input["Source Images"]
        HiRes[hi-res.jpg<br>1400px+]
    end

    subgraph Processing["Processing"]
        Sharp[Sharp Library]
        ColorExtract[Color Extraction]
        Satori[Satori + Sharp]
    end

    subgraph Output["Generated Assets"]
        Medium[medium.jpg<br>800px]
        Avatar[avatar.jpg<br>128px]
        Colors[album-colors.json<br>album-swatches.json]
        OGImage[OG Images<br>1200x630]
    end

    HiRes --> Sharp
    Sharp --> Medium
    Sharp --> Avatar

    HiRes --> ColorExtract
    ColorExtract --> Colors

    HiRes --> Satori
    Colors --> Satori
    Satori --> OGImage
```

## Caching Strategy

### Build Cache

```bash
node_modules/.cache/assets/
├── images/        # Processed images
└── og/            # Generated OG images
```

### GitHub Actions Cache

```yaml
# Cache key includes:
# - OS
# - pnpm-lock.yaml hash
# - scripts/ hash (bust on script changes)
```

### R2 Cache Headers

```javascript
// 1-year cache for static assets
'Cache-Control': 'public, max-age=31536000'
```

## Output Structure

```
dist/
├── index.html
├── assets/
│   ├── index-[hash].js
│   ├── index-[hash].css
│   └── vendor-[hash].js
├── collection.json
├── tv.json              # /tv videos, written by the scrapper
├── compilations.json    # who plays on the "Various" records, written by the scrapper
├── tv-rooms/            # /tv room photos (site assets, not R2)
├── release-rooms/       # album and home listening rooms (site assets, not R2)
├── header-depth/        # moving header layers and foreground masks
├── artist-walls/        # artist poster walls (site assets, not R2)
├── sitemap.xml
├── album-colors.json
├── album-swatches.json
├── wrapped.json
├── album/
│   └── {slug}/
│       ├── index.json
│       ├── {slug}-hi-res.jpg
│       └── {slug}-medium.jpg
├── artist/
│   └── {slug}/
│       ├── index.json
│       ├── {slug}-hi-res.jpg
│       ├── {slug}-medium.jpg
│       └── {slug}-avatar.jpg
└── og-images/
    └── {slug}.png
```

The build copies `public/header-depth/` as supplied. When changing a room
mask, [regenerate its layers](../frontend/index-headers.md#processing-a-decomposition)
and include the changed WebPs with the converter update. Deploy `mask.webp`
and `middle.webp` together for `pop` and `soul-funk` so tabletop objects
appear exactly once.

The [box set table](../frontend/release-room.md#box-set-table) uses an intact
photo and a foreground mask made from the leaves. Include its static
photo and all three depth files in the same deployment.

## Environment Variables

### Development

No special environment needed - uses local `/public/` files.

### Production Build

```bash
# Required for R2 sync
R2_ACCOUNT_ID=your-account-id
R2_ACCESS_KEY_ID=your-access-key
R2_SECRET_ACCESS_KEY=your-secret-key
R2_BUCKET_NAME=russ-fm-assets
R2_PUBLIC_DOMAIN=https://assets.russ.fm
```

### Build-time Variables

```bash
# Feature flags
VITE_SCROBBLING_ENABLED=true

# Optional sitemap base URL override
SITEMAP_BASE_URL=https://russ.fm
```

## Performance Optimizations

### Code Splitting

- Vendor chunks (react, ui, animation, chart, utils)
- Route-based lazy loading
- CSS code splitting

### Image Optimization

- Only two sizes: hi-res (1400px), medium (800px)
- JPEG quality: 85%
- Sharp for fast processing

### Build Speed

- Incremental image processing (skip unchanged)
- Color extraction caching
- Parallel asset generation

## Related Documentation

- [Asset Processing](./asset-processing.md) - Detailed asset pipeline
- [Deployment](./deployment.md) - CI/CD and production deployment
- [Configuration](../development/configuration.md) - Build configuration options
