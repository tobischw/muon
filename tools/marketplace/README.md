# Muon marketplace (local)

A real marketplace server for [`muon-marketplace/1.2`](../../docs/marketplace-protocol.md): the static `index.json` plus the server API (§6) for search, pages, extension documents, category counts and star ratings, with publishing and yanking. Its data lives in a folder on disk. Plain Node 20+, no dependencies.

## Setup in 30 seconds

```sh
pnpm marketplace                         # serves http://127.0.0.1:7338/v1, data in ~/.muon-marketplace
node tools/marketplace/cli.mjs seed      # in another terminal: publish the sample extensions
```

In Muon, add the source `http://127.0.0.1:7338/v1`. It calls itself "Muon Marketplace (local)".

The first `serve` creates the data dir and a publisher token, and prints the token once. The CLI reads it from the data dir, so on the same machine you never type it.

## Publishing your own

```sh
pnpm marketplace:publish path/to/my-extension          # packs the folder, then uploads it
pnpm marketplace:publish my-extension-1.0.0.tgz        # or upload a package you packed yourself
pnpm marketplace:publish --skills path/to/my-skills --id acme.my-skills   # a folder of skills, as a skill pack
```

`--skills` makes a folder of skill folders a skill pack first: it writes the folder's `muon-extension.json` with only `contributes.skills`, and a README, as [`pack.mjs --skills`](../mock-marketplace/README.md#skill-packs) does.

The server checks the package with the same rules as `validate.mjs`: safe entries, `muon-extension.json` at the root, the manifest schema and the rules beyond it. It computes `sha256`, `size`, `permissions`, `contributes` and, for versions with skills, `skills` itself. The entry's name, description, categories, keywords, icon and publisher name come from the newest version that isn't yanked.

A published version never changes. To fix something, publish a new version; publishing the same version again is refused (`409 conflict`).

## Yanking

```sh
node tools/marketplace/cli.mjs unpublish acme.my-extension@1.2.0 --reason "breaks on Windows"
node tools/marketplace/cli.mjs unpublish acme.my-extension@1.2.0 --undo
```

A yanked version leaves `index.json` and search, so no client installs it or updates to it, but it stays in the extension document marked `"yanked": true`, and its files stay where they were, so installs already under way finish (§3.6). When every version is yanked, the extension leaves the index and search too. `--undo` lists it again.

## The CLI

`node tools/marketplace/cli.mjs <command>`:

| Command | What |
|---|---|
| `serve [--port 7338] [--host 127.0.0.1] [--data <dir>] [--rate-limit 600] [--rating-limit 30] [--quiet]` | Run the server. Prints the URL, the data dir and where the token is. `--rate-limit` is API requests per minute per client, `--rating-limit` ratings posted per minute per client; `0` turns either off. `--quiet` drops the request log. |
| `publish <folder \| file.tgz> [--url <base>] [--data <dir>]` | Pack a folder (or read a `.tgz`) and upload it. With `--skills <folder> --id <publisher.name>` (and optionally `--version`, `--name`, `--description`, `--publisher`), make a folder of skills a skill pack first. |
| `unpublish <id>@<version> [--reason <text>] [--undo] [--url] [--data]` | Yank a version, or with `--undo` list it again. |
| `list [--data <dir>]` | Every extension and version in the data dir, yanked ones marked. It reads the files, so it works with the server stopped. |
| `seed [--url <base>] [--data <dir>]` | Publish the sample extensions and their sample ratings to a running server (below). |

`--data` defaults to `$MUON_MARKETPLACE_DATA`, then `~/.muon-marketplace`. `--url` defaults to `http://127.0.0.1:7338/v1`. Commands that talk to the server take the token from `$MUON_MARKETPLACE_TOKEN`, or else from the data dir. When nothing answers at the URL they say so: start the server with `pnpm marketplace`.

## Seeding

`seed` publishes every Muon extension folder in [`../mock-marketplace/extensions/`](../mock-marketplace/extensions/), skipping Claude Code plugin folders as `build.mjs` does. Versions already published are skipped, so seeding twice changes nothing. From the mock's `catalog.json` it carries over:

- each version's publish date, so sorting by "updated" means something;
- each extension's download count, as its starting count. It applies only when seeding creates the extension, so re-seeding never resets real counts;
- `featured` and `verifiedPublishers`, which replace the local ones.

The catalog's `name`, `displayName` and `generatedAt` are the mock's and aren't copied. Its categories are the eleven the manifest schema allows, which the local marketplace already has.

It also sets the ratings in [`sample-ratings.json`](sample-ratings.json), so the Extensions view has stars to show. **They are made up**: sample data for the demo, not reviews. Each extension's counts by stars (`{"5": 150, "4": 30, …}`) become ratings from the clients `sample-0001`, `sample-0002`, …, through `PUT /v1/extensions/<id>/sample-ratings` (below). That replaces only earlier `sample-` ratings and leaves real ones alone, and writes nothing when the counts haven't changed, so seeding twice changes nothing. To drop them, delete the `sample-` keys from `ratings/<id>.json` while the server is stopped.

## The data dir

```text
~/.muon-marketplace/
  marketplace.json                   name, displayName, categories, featured, verifiedPublishers
  publisher-token                    the publishing secret, mode 0600
  extensions/<id>.json               one record per extension: download count and every version
  packages/<id>/<version>/           the .tgz, muon-extension.json, README.md, CHANGELOG.md, icon
  ratings/<id>.json                  one rating per client: {"<client>": {"stars", "version", "at"}}
```

Everything is plain JSON and files: there's no database to run, back up or migrate, and `cp -r` copies a marketplace. One file per extension keeps every write small, and a publish or yank rewrites just that extension's record. Packages sit apart from the records because they are immutable and served as they are.

Every write goes to a temporary file that is renamed into place, so a crash never leaves half a file. A version's files are written to a staging folder and moved into `packages/` in one rename, before its record is saved; a crash in between leaves files that no record lists, which are never served and are replaced by the next publish of that version. Download counts are kept in memory and saved a few seconds after a download and when the server stops, so a crash loses at most those few seconds of counts.

`marketplace.json` is read when the server starts. Edit it while the server is stopped, or change `featured` and `verifiedPublishers` while it runs with `PATCH /v1/marketplace` (below).

## HTTP

Under `http://127.0.0.1:7338/v1`:

| Request | Answer |
|---|---|
| `GET /` | The root document (§6.1), advertising `search`, `extensions/{id}`, `categories` and `ratings` (`extensions/{id}/ratings`). |
| `GET /index.json` | The static index (§3), with `capabilities`, without yanked versions. |
| `GET /search?q=&category=&publisher=&contributes=&muon=&sort=&page=&pageSize=` | One page of index entries (§6.2). `contributes=externalAgents,themes` keeps entries whose offered version adds one of those kinds. |
| `GET /extensions/<id>` | The extension document: every version, yanked ones flagged (§6.3). |
| `GET /extensions/<id>/index.json` | The entry as `index.json` lists it, like the static mock. |
| `GET /categories` | Category counts (§6.4). |
| `POST /extensions/<id>/ratings` | `{"stars": 1–5, "version": "<a published version>", "client": "<install id>"}`, at most 4 KB, no token. `200` with `{"rating": {"average", "count"}, "stars"}`. Rating again from the same client replaces its rating. `400 bad_request`, `404` (unknown extension or version), `413`, `429`. |
| `GET /extensions/<id>/ratings/mine?client=<id>` | `{"stars": n}`, or `{"stars": null}` when that client hasn't rated it. |
| `PUT /extensions/<id>/sample-ratings` | Counts by stars, `{"5": n, …}`: replaces the extension's `sample-` ratings (`seed` uses it; this server only). |
| `GET /extensions/<id>/<version>/<file>` | A published file. Serving a `.tgz` counts a download. |
| `POST /publish` | A `.tgz` body. `201` with the version entry; `401`, `409`, `413` (over 20 MB) or `422 invalid_package` with `problems`. |
| `POST /extensions/<id>/<version>/yank` | Optional body `{"reason": "…"}`. `200` with the version entry. |
| `POST /extensions/<id>/<version>/unyank` | `200` with the version entry. |
| `PATCH /marketplace` | `{"featured"?: [ids], "verifiedPublishers"?: [publisher ids]}` replaces those lists. |

`POST /publish`, yank, unyank, `PATCH /marketplace` and `PUT …/sample-ratings` need `Authorization: Bearer <token>`. `POST /publish` also takes two import options, which `seed` uses: `?publishedAt=<RFC 3339>` sets the version's publish date, and `?downloads=<n>` sets the starting count of a new extension.

Every `200` carries a strong `ETag` and answers `If-None-Match` with `304`. `Cache-Control` is `max-age=300` for the root document and categories, `max-age=60` for search, extension documents and `index.json` (publishing changes them), and a year, `immutable`, for package files. Errors are `{"error": {"code", "message"}}`; other methods get `405` with `Allow`. API requests are rate-limited per client IP with a token bucket (600 a minute by default, bursting to 600); past it they get `429 rate_limited` with `Retry-After`. Posted ratings also count against a stricter bucket of their own, 30 a minute by default. Package and other file downloads are never limited. Ratings responses carry `Cache-Control: no-store`.

### Ratings

Each entry in `index.json`, search and extension documents carries `"rating": {"average": 4.6, "count": 200}` once someone has rated it: `average` is the mean of every client's stars, rounded to one decimal. Each client has one rating per extension, whatever version it rated; `client` is an opaque install id (Muon sends a UUID-shaped id of its own for each source), at most 64 letters, digits and dashes. A rating changes entries but not `generatedAt`, since nothing was published.

`sort=rating` lists rated entries by a Bayesian average, so a few ratings can't outrank many:

```text
score = (C·m + sum of stars) / (C + n)        C = 5, m = 3.5
```

Every extension starts with five imaginary 3.5-star ratings: a single 5-star rating scores 3.75, and 200 ratings averaging 4.6 score about 4.57. Ties go to more ratings, then the name and id. Unrated entries come after every rated one, by name.

### Search ranking

Terms are split on whitespace and matched case-insensitively against the display name, the id, keywords, the publisher's id and name, and the description. Every term must match. The last term may match the start of a word ("guar" finds Guardrails, so results follow typing); earlier terms must match whole words. Each term scores the best of:

| Match | Score |
|---|---|
| The id, the id's name part or the display name exactly | 100 |
| The display name starts with the term | 50 |
| A word of the display name or of the id's name part | 30 (25 as a word's start) |
| A keyword | 20 (15) |
| The publisher's id or name | 15 (12) |
| The description | 10 (8) |

An entry's relevance is the sum over terms. Ties go to more downloads, then the name, then the id. With an empty `q`, `relevance` is browse order: `featured` first in their order, then by downloads. The `downloads`, `updated` and `name` sorts also fall back to the name and the id, so every order is total and pages never overlap.

## How it differs from the mock

[`../mock-marketplace/`](../mock-marketplace/) on port 7337 is a static fault-injection fixture: `build.mjs` writes a folder of files and `server.mjs` serves them, with switches for slow downloads and bad checksums. It speaks `muon-marketplace/1` only, has no API, and changes only when you rebuild it. This server is the real thing on port 7338: it keeps state, has the server API, accepts uploads, yanks and counts downloads. Both pass `validate.mjs`; this one at the server level too.

```sh
node tools/mock-marketplace/validate.mjs http://127.0.0.1:7338/v1    # ok: … conforms to muon-marketplace/1.1 (server)
pnpm test:marketplace                                                # both tool suites
```

## Starting it at login (macOS)

Optional, and nothing here installs it. A launchd agent in `~/Library/LaunchAgents/dev.muon.marketplace.plist` would have `Label` `dev.muon.marketplace`, `ProgramArguments` set to the absolute path of `node`, the absolute path of `tools/marketplace/cli.mjs`, `serve` and `--quiet`, `RunAtLoad` and `KeepAlive` set to true, and `StandardErrorPath` pointing at a log file. Load it with `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.muon.marketplace.plist` and remove it with `launchctl bootout gui/$(id -u)/dev.muon.marketplace`. launchd sends `SIGTERM` on stop, which saves pending download counts. Start it by hand once first, so you see the token when it's created.
