# The site

`site/` is the landing page and the docs, a static Vite build separate from the app's. It's published
on GitHub Pages at <https://tobischw.github.io/muon/>.

## How it deploys

`.github/workflows/pages.yml` runs on every push to `main` that changes something the site is built
from: `site/`, the screenshots in `docs/images/`, the brand art (`src/features/brand/`, `tools/brand/`),
`package.json` (the version the download links name) or the lockfile. It can also be started by hand
(Actions → Pages → Run workflow).

The build job runs `pnpm site:build` and uploads `site/dist`. The deploy job publishes it to the
`github-pages` environment. Only the deploy job can write to Pages, and it runs no code from the
repository. Deploys run one at a time and are never cancelled halfway.

In the repository's settings, Pages must have **GitHub Actions** as its source.

## Base path and address

A project page is served under a subpath (`/muon/`), not at a domain root. Two variables tell the
build where it's published:

- `MUON_SITE_BASE` is the path the site is served under. It defaults to `/`. It becomes Vite's
  `base`, so scripts, styles, screenshots, fonts and icons load from under it. The router strips it
  from the address bar and adds it to every link (`site/src/router.ts`).
- `MUON_SITE_URL` is the full address, without a trailing slash. Canonical links, social cards, the
  sitemap and `robots.txt` are built from it. It defaults to `https://tobischw.github.io/muon`.

When either one is set, the build fails unless the path of `MUON_SITE_URL` equals `MUON_SITE_BASE`.
A mismatch would send search engines to pages that don't exist. A local build that sets neither
keeps the defaults.

Every page, including each docs page (`docs/multiplayer/relays/index.html`) and `404.html`, gets its
own copy of `index.html` with its head filled in. Deep links work on any static host without rewrite
rules.

`sitemap.xml` is published at `/muon/sitemap.xml`. `robots.txt` is still generated, but crawlers
read it only at a domain root, so it has no effect under `/muon/`. It takes effect once the site
has its own domain. Until then, submit the sitemap in Google Search Console instead.

`site/src/build.test.ts` (part of `pnpm test`) builds the site both at a root and under `/muon/`. It
checks that every link, asset, head URL and sitemap entry resolves to a file in the output. CI also
runs `pnpm site:build` with the base, so a break shows up before a deploy.

## Previewing with the base

```sh
MUON_SITE_BASE=/muon/ pnpm site:build
MUON_SITE_BASE=/muon/ pnpm exec vite preview --config site/vite.config.ts
```

Then open <http://localhost:4173/muon/>. `pnpm site:dev` also honors `MUON_SITE_BASE`.

## Moving to a custom domain

1. Set the domain in the repository's Pages settings, and point the domain's DNS at GitHub Pages as
   GitHub's instructions describe.
2. Add `site/public/CNAME` containing just the domain (for example `muon.dev`), so every deploy keeps it.
3. In `pages.yml` (and the base-path build in `ci.yml`), build with `MUON_SITE_BASE=/` and
   `MUON_SITE_URL=https://muon.dev`.
4. Change the default `SITE_URL` in `site/src/urls.ts` to the new address.

`robots.txt` then takes effect too.
