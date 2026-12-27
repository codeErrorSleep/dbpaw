# DbPaw Website (Astro)

Marketing site for DbPaw powered by Astro.

## Commands

Use Node.js 24.15+ and Bun 1.3.10. From the repository root, the build installs the website dependencies from its own lockfile.

```bash
bun run website:build
bun run website:dev
```

## Data source

- Latest release metadata comes from `https://api.github.com/repos/codeErrorSleep/dbpaw/releases/latest`.
- If GitHub API is unavailable during build, the site falls back to `src/config/fallback.ts`.

## Cloudflare Pages

- Set `NODE_VERSION=24.15.0` and `BUN_VERSION=1.3.10`.
- Build command: `bun run website:build` (from repo root)
- Output directory: `website/dist`
