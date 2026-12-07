# The Muon marketplace protocol (`muon-marketplace/1.2`)

Status: version 1.2, 2026-12-07. This document is for anyone who wants to host extensions for Muon. Muon can use any number of marketplaces at once (called *sources*), and every source speaks this protocol.

A conforming marketplace is **a folder of static files**: one `index.json` plus the files it points to. Any static host works, including GitHub Pages, an S3 bucket or a git repository's raw files. Muon downloads the index and searches it locally, so a source needs no server code.

A source with many extensions MAY also run the **server API** (§6, new in 1.1): search and pagination on the server, one document per extension, and optionally star ratings (§6.8). It is optional and backward compatible. A 1.1 server still serves the static `index.json`, so 1.0 clients and tools keep working, and a 1.1 client falls back to the index whenever a source doesn't advertise the API.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

Reference material:
- The JSON Schemas: [`schemas/marketplace-index.schema.json`](schemas/marketplace-index.schema.json) (the index), [`schemas/marketplace-api.schema.json`](schemas/marketplace-api.schema.json) (the server API's responses) and [`schemas/muon-extension.schema.json`](schemas/muon-extension.schema.json) (the manifest inside each package).
- The static reference implementation: [`tools/mock-marketplace/`](../tools/mock-marketplace/). It has a static server, a `pack` tool that turns an extension folder into a package plus its index entry, and a `validate` tool that checks a marketplace, a package or a folder against this document.
- The server reference implementation: [`tools/marketplace/`](../tools/marketplace/), a marketplace with the server API, ratings, publishing and yanking.

---

## 1. Sources

A source is identified by its **base URL**, for example `https://extensions.example.com/v1`.

- The base URL MUST use `https`. Plain `http` is allowed only for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`), for local development.
- It MUST NOT contain credentials (`user:password@`), a query or a fragment.
- Users may paste the URL with a trailing `/` or `/index.json`; clients strip both.

Every other URL in this protocol (packages, manifests, READMEs, icons) follows the same rules, and so does every redirect: **redirects MUST lead to `https` URLs**.

## 2. Files

All requests are plain `GET`s. A server SHOULD also answer `HEAD`.

| Path (relative to the base URL) | Required | Content |
|---|---|---|
| `index.json` | yes | The index (§3). |
| Any path the index names | yes | Packages, manifests, READMEs, changelogs and icons (§4). |
| `extensions/<id>/index.json` | no | One index entry (§3.2) on its own, for linking to a single extension. Clients MUST NOT depend on it. |
| The server API's paths | no | Only on sources that advertise it (§6). |

The recommended layout, which the reference tools produce:

```text
<base>/
  index.json
  extensions/<id>/index.json                       optional
  extensions/<id>/<version>/<id>-<version>.tgz     the package
  extensions/<id>/<version>/muon-extension.json    the manifest, served on its own
  extensions/<id>/<version>/README.md              optional
  extensions/<id>/<version>/CHANGELOG.md           optional
  extensions/<id>/<version>/icon.svg               optional (or icon.png)
```

### Resources

A *resource* is a string in the index that names a file:

- **A relative path** resolves against the base URL as a directory (`<base>/` + path). It MUST NOT start with `/`, MUST NOT contain `..` segments, and MUST resolve to a URL under the base URL.
- **An absolute URL** is allowed, for example to put packages on a CDN. It MUST follow the rules in §1.

## 3. The index

`GET <base>/index.json` returns a JSON object (`Content-Type: application/json`), at most **8 MB**.

### 3.1 Top level

| Field | Type | Required | Rules |
|---|---|---|---|
| `schemaVersion` | integer | yes | `1` for this version of the protocol. |
| `name` | string | yes | A slug, `^[a-z0-9][a-z0-9-]{0,63}$`. Clients use it as the source's suggested id. |
| `displayName` | string | yes | 1–60 characters. Shown in the trust prompt and next to entries. |
| `generatedAt` | string | yes | RFC 3339 date-time. |
| `categories` | `{id, displayName}[]` | no | The categories this source uses, in display order. |
| `featured` | string[] | no | Extension ids to list first when browsing, in order. Each MUST be listed in `extensions`. |
| `capabilities` | object | no | *1.1.* The server API this source offers (§6.1). Static sources leave it out. |
| `extensions` | entry[] | yes | One entry per extension id (§3.2). |

### 3.2 Entries

| Field | Type | Required | Rules |
|---|---|---|---|
| `id` | string | yes | `publisher.name`, matching `^[a-z0-9][a-z0-9-]{0,38}\.[a-z0-9][a-z0-9-]{0,63}$`. Unique within the index. The `muon.` publisher is reserved. |
| `displayName` | string | yes | 1–40 characters. |
| `description` | string | yes | At most 200 characters, one sentence. |
| `publisher` | object | yes | `id` (MUST equal the part of `id` before the dot), `displayName`, and `verified` (boolean, default `false`). `verified` is the source's claim that it checked who the publisher is. |
| `categories` | string[] | yes | Category ids. They SHOULD appear in the top-level `categories`. |
| `keywords` | string[] | no | Search terms. |
| `icon` | string | no | `lucide:<name>`, or a resource that is an `.svg` or `.png` file of at most 256 KB. |
| `downloads` | integer | no | For sorting; default 0. |
| `updatedAt` | string | no | RFC 3339; usually the newest version's `publishedAt`. |
| `rating` | object | no | *1.1.* The source's star rating summary (§6.8): `average`, a number from 1 to 5 rounded to one decimal, and `count`, the number of ratings (at least 1). Left out when the extension has no ratings, and always by sources that don't take ratings. Clients ignore a `rating` that breaks these rules, not the entry. |
| `versions` | version[] | yes | At least one, **newest first**, no duplicates (§3.3). |

### 3.3 Versions

| Field | Type | Required | Rules |
|---|---|---|---|
| `version` | string | yes | Semver. Prereleases are allowed; build metadata is not. |
| `engines.muon` | string | yes | The Muon versions it runs on, as a range (below). It MUST equal the manifest's `engines.muon`. |
| `publishedAt` | string | yes | RFC 3339. |
| `size` | integer | yes | The package's size in bytes, 1 to 20 MB (20,971,520). |
| `sha256` | string | yes | The package's SHA-256, as 64 lowercase hex digits. |
| `download` | resource | yes | The package (§5). |
| `manifest` | resource | yes | The package's `muon-extension.json`, served on its own (§5.3). |
| `readme`, `changelog` | resource | no | Markdown, at most 1 MB each. |
| `permissions` | string[] | yes | Computed from the manifest (§3.4). |
| `contributes` | object | yes | Computed from the manifest (§3.4). |
| `yanked` | boolean | no | *1.1.* The publisher withdrew this version (§3.6). Default `false`. |
| `skills` | `{name, description}[]` | no | *1.2.* The skills this version adds, computed from its package (§3.4). Left out when it adds none. |

**Version ranges** use npm's syntax: comparators (`>=0.2.0`, `<0.4.0`, `=1.0.0`) separated by spaces, caret (`^0.3.0`) and tilde (`~0.3.1`) ranges, `*` and x-ranges (`0.3.x`), and alternatives joined with `||`. Clients also accept commas between comparators. A range a client can't read matches no version.

### 3.4 Computed fields

`permissions` and `contributes` let a client show what an extension does before downloading it. A source MUST compute them from the version's manifest with these rules (the `pack` tool does it for you):

**`permissions`** is the sorted, de-duplicated list of:

| Id | When |
|---|---|
| each string in the manifest's `permissions` | declared by the extension's code |
| `commandHooks:<Event>` and `shell:hooks.<Event>` | for each event in `contributes.hooks` |
| `mcp:<server>` | for each key in `contributes.mcpServers` |
| `shell:<commandId>` | for each command in `contributes.commands` with `shell` |
| `provider:<id>` | for each file in `contributes.providers`, where `<id>` is that provider file's `id` |
| `externalAgent:<id>` | for each entry in `contributes.externalAgents` |
| `skills`, `instructions`, `writingStyles`, `settings`, `previews`, `panels` | when that contribution list is non-empty |
| `theme` | when `contributes.themes` is non-empty |
| `presets` | when `contributes.permissionPresets` is non-empty |
| `skills:scripts` | *1.2.* when a `contributes.skills` folder holds a script: an executable file, or one whose extension is `sh`, `bash`, `zsh`, `fish`, `py`, `js`, `mjs`, `cjs`, `ts`, `rb`, `pl`, `php`, `ps1`, `lua` or `swift`. The only id computed from the package's files rather than its manifest. |

**`contributes`** maps each key of the manifest's `contributes` to a count: the length of a list, the number of keys of `mcpServers`, and for `hooks` the number of hook commands across all events. Zero counts are left out.

Its keys are the **contribution kinds**, named exactly as in the manifest: `externalAgents`, `themes`, `editorThemes`, `mcpServers`, `providers`, `skills`, `commands`, `hooks`, `panels`, `previews`, `settings`, `instructions`, `writingStyles`, `permissionPresets`, `composerActions` and `statusItems`. Later manifest versions may add kinds; they appear here under their manifest key with no change to the protocol. Search filters on them (`contributes`, §6.2).

**`skills`** (1.2) lists, in the manifest's `contributes.skills` order, the `name` and `description` from each skill folder's `SKILL.md` frontmatter, as written (a `>` or `|` block joined as YAML joins it). Every skill has both, or Muon refuses the package (docs/extensions-design.md §9). A source SHOULD list it for every version with skills, so people see what a skill pack does before installing it; a 1.1 source leaves it out and still conforms. Clients show at most 100 skills and the first 300 characters of each description, and treat a list that breaks the schema as none, never as a reason to drop the version.

These fields are informational. Before asking for consent, Muon downloads the package, checks its `sha256`, computes the real list from the package itself (provider files included), and records what was granted. Muon's own ids also carry a hash of each contribution's details, so an update that changes a command, matcher or host asks again even when the ids above stay the same. A source that gets these fields wrong only produces a misleading list.

### 3.5 Forward compatibility

- Clients MUST ignore fields they don't know, at every level. New optional fields can be added without changing `schemaVersion`.
- Clients MUST refuse an index whose `schemaVersion` they don't know, and say so ("speaks muon-marketplace/2").
- A client SHOULD skip an entry or version that breaks a rule above, rather than rejecting the whole index.

### 3.6 Yanked versions

A publisher can withdraw a version without deleting it, for example after shipping a bug. A withdrawn version is *yanked*:

- A client MUST NOT choose a yanked version for a new install or an update, and MUST refuse to install one explicitly. Copies already installed keep working; nothing is removed from users' machines.
- Its files stay where they were, because published versions are immutable (§4) and an install already under way may still need them.
- A source SHOULD leave yanked versions out of `index.json` and out of search results (§6.2), so that 1.0 clients, which don't know the flag, never offer them. It lists them, with `"yanked": true`, only in the extension document (§6.3). An entry whose versions are all yanked is left out of `index.json` and search, but its document is still served.

## 4. HTTP behavior

### Caching

- A server SHOULD send a strong `ETag` with every file and answer `If-None-Match` with `304 Not Modified`.
- A server SHOULD send `Cache-Control: max-age=<seconds>` with `index.json`. `max-age=300` is the recommended value.
- Clients revalidate the index with `If-None-Match` once `max-age` has passed (300 seconds when there's none, and at most 24 hours). They keep the last good index on disk and use it when the source can't be reached.
- **A published version is immutable.** Its package, manifest and other files MUST NOT change once listed. To fix something, publish a new version. A client may cache them indefinitely.

### Errors

- Errors use ordinary HTTP status codes: `404` for a missing file, `405` for a method other than GET or HEAD, and `5xx` for server trouble.
- A server SHOULD return an error body of `{"error": {"code": "<snake_case>", "message": "<text for people>"}}` with `Content-Type: application/json`. Clients show the message but MUST NOT depend on it.
- When an index can't be fetched or parsed, clients keep using the cached copy and show the error on the source.

### Limits and timeouts

| What | Limit |
|---|---|
| `index.json` | 8 MB |
| A package (`.tgz`) | 20 MB |
| A package, unpacked | 100 MB and 5,000 entries |
| Manifests, READMEs and changelogs | 1 MB each |
| Icons | 256 KB |
| Time to the first byte of a response | 15 s |
| Stall while reading a body | 30 s |
| Redirects | 5, to https only |

Clients refuse anything over a limit. Servers MUST stay under them.

## 5. Packages

### 5.1 Format

- A package is a gzip-compressed tar archive (ustar or GNU), named `<id>-<version>.tgz` by convention.
- `muon-extension.json` MUST be at the archive root, with the files it names relative to it. Clients MAY also accept an archive whose only top-level entry is a folder containing the manifest.
- Entries MUST be regular files or directories. Symlinks, hard links, devices and FIFOs MUST NOT appear.
- Paths MUST be relative, MUST NOT contain `..` segments and MUST NOT use `\`.
- The manifest MUST validate against `schemas/muon-extension.schema.json` and the rules in [the extensions design](extensions-design.md) §4–§6. Its `id` and `version` MUST equal the entry's `id` and the version's `version`.

Archives SHOULD be reproducible: entries sorted by path, mtime 0, uid and gid 0, mode `0644` for files (`0755` for executables) and `0755` for directories. `pack` does this, so packing a folder twice gives the same sha256.

### 5.2 Integrity

Before extracting anything, a client:

1. downloads the package, refusing more than `size` bytes;
2. checks that its SHA-256 equals `sha256`, and installs nothing if it doesn't;
3. extracts it to a staging folder, refusing any entry §5.1 forbids;
4. checks that the extracted `muon-extension.json` is equal, as JSON, to the published manifest the user consented to (§5.3), and that the id and version match.

The integrity of a package rests on the index's `sha256`, and the index's integrity rests on https. Signed indexes and packages are planned for a later version of the protocol.

> **TODO (before a public marketplace): signing.** Packages and indexes carry no signature today, so a source that is compromised (or a plain-http loopback source during development) can serve any package with a matching `sha256`. Per the extensions design §16, answer 4, signing (minisign or sigstore, as Open VSX does) must land before Muon ships with a public marketplace as a default source. Until then, release builds ship with **no** default source (§7), and only https sources (or loopback, added by hand) can be added. The design to settle: what is signed (the index, each version entry, or the package bytes), where publisher keys come from and how they're pinned per source, and what the trust prompt shows.

### 5.3 The published manifest

Each version's `manifest` resource is the exact `muon-extension.json` inside its package. Clients fetch it before downloading to show the install consent dialog, including exact command lines, hook matchers and network origins. Because of step 4 above, an archive whose manifest differs from the published one is refused, so consent always covers what actually installs.

## 6. The server API (1.1, optional)

A source whose index grows past what a client should download whole MAY answer searches and pages itself. Every API endpoint is a plain `GET` returning JSON (`Content-Type: application/json`), except posting a rating (§6.8). Everything in §1–§5 still applies: the API adds endpoints and changes nothing about packages, manifests, READMEs, changelogs, icons or their URLs.

### 6.1 Discovery

A source advertises the API with a **root document** at `GET <base>/` (the base URL with a trailing slash):

```json
{
  "schemaVersion": 1,
  "protocol": "muon-marketplace/1.2",
  "name": "muon-local",
  "displayName": "Muon Marketplace (local)",
  "extensionCount": 21,
  "categories": [{ "id": "hooks", "displayName": "Hooks" }],
  "featured": ["muon-samples.guardrails"],
  "capabilities": {
    "search": "search",
    "extension": "extensions/{id}",
    "categories": "categories",
    "ratings": "extensions/{id}/ratings"
  }
}
```

| Field | Type | Required | Rules |
|---|---|---|---|
| `schemaVersion` | integer | yes | `1`, as in the index. |
| `protocol` | string | no | `muon-marketplace/1.2`. Informative. |
| `name`, `displayName` | string | yes | As in the index (§3.1). |
| `extensionCount` | integer | no | Extensions listed in `index.json`. |
| `categories`, `featured` | | no | As in the index (§3.1). |
| `capabilities.search` | resource | yes | The search endpoint (§6.2). |
| `capabilities.extension` | string | yes | The extension document (§6.3): a resource template in which `{id}` is replaced by the extension id. |
| `capabilities.categories` | resource | no | Category counts (§6.4). |
| `capabilities.ratings` | string | no | Star ratings (§6.8): a resource template with `{id}`, like `extension`. Only sources that take ratings list it. |

Capability values are resources (§2): relative paths resolve against the base URL, and absolute https URLs are allowed, so the API can live on another host than the files.

The same `capabilities` object MAY also appear in `index.json` (§3.1), for tools that read the index, and for hosts that can't serve JSON at `<base>/`.

A client discovers the API like this:

1. `GET <base>/` with `Accept: application/json`. If the answer is a JSON object with `schemaVersion: 1` and string values for `capabilities.search` and `capabilities.extension`, the source has the API, and the client need not fetch `index.json` at all.
2. Otherwise (a 404, HTML, anything else), it fetches `index.json`. If that has `capabilities`, the client MAY use the API for searches and details; if not, the source is static and the client searches the index locally.

Static sources do nothing: they don't advertise, and clients fall back to the full index. The root document is cached like the index (§4).

### 6.2 Search

`GET <search>?q=&category=&publisher=&contributes=&muon=&sort=&page=&pageSize=`

| Parameter | Default | Meaning |
|---|---|---|
| `q` | empty | Free text. Terms are separated by whitespace and matched case-insensitively. Every term MUST match some field (name, id, keywords, publisher or description). The last term SHOULD also match as a prefix, so results follow typing. |
| `category` | none | Only entries with this category id. |
| `publisher` | none | Only entries whose `publisher.id` is this. |
| `contributes` | none | Contribution kinds (§3.4), comma-separated: `externalAgents,themes`. Only entries whose *offered version* counts at least one of them in its `contributes`. The offered version is the newest one that isn't yanked; with `muon`, the newest one that isn't yanked and runs on that version. A kind the server doesn't know matches nothing; it is not an error. Empty: no filter. |
| `muon` | none | A Muon version (`0.3.1`). Only entries that have a non-yanked version whose `engines.muon` includes it. |
| `sort` | `relevance` | `relevance`, `downloads` (most first), `updated` (newest `updatedAt` first), `name` (by `displayName`, case-insensitive) or, on sources with `capabilities.ratings`, `rating` (best rated first, below). Ties fall back to `name`, then `id`, so the order is total and pages never overlap. With an empty `q`, `relevance` means browse order: `featured` ids first in their listed order, then by downloads. |
| `page` | `1` | 1-based page number. |
| `pageSize` | `20` | Entries per page. Values above **50** are treated as 50. |

The response:

```json
{ "items": [ { "id": "muon-samples.guardrails", "…": "…" } ], "total": 3, "page": 1, "pageSize": 20 }
```

| Field | Type | Rules |
|---|---|---|
| `items` | entry[] | Index entries (§3.2), exactly as `index.json` lists them: the same shape, with yanked versions left out. Empty past the last page. |
| `total` | integer | Matching entries across all pages. |
| `page`, `pageSize` | integer | The page served and the page size used (after the cap). |
| `nextPage` | integer | The next page number. Present only when there are more results. |

**`sort=rating`** ranks by a Bayesian average, so a few high ratings don't beat many good ones. Each rated entry scores

```text
score = (C × m + Σ stars) / (C + n)        C = 5, m = 3.5
```

where `n` is its number of ratings and `Σ stars` their sum: its average pulled toward 3.5 stars as if it had 5 more ratings of 3.5. One rating of 5 stars scores 3.75, and 200 ratings averaging 4.6 score 4.57, so the second ranks first. Higher scores come first, ties go to more ratings, then `name` and `id`. Entries without ratings come after every rated one, by `name` and `id`. Servers MUST use these constants, so that clients merging several sources (§7) compare scores on one scale; a client that has only the rounded `average` computes `Σ stars` as `average × count`. A server without ratings doesn't have to accept `rating`, and clients don't send it there.

A parameter that isn't a known value (a `sort` it doesn't know, a `page` below 1, a `pageSize` below 1, a `muon` that isn't a version) gets a `400` with code `bad_request`. Unknown parameters are ignored, so later versions can add filters.

**Why `contributes` needs no new index field.** Every version already carries its `contributes` counts (§3.4), required since `muon-marketplace/1`, so every conforming index already says what each extension adds; the filter only reads them. A static source does nothing: clients apply the same rule to its index. Judging the offered version, rather than any version, keeps the filter in line with what the list shows and what an install would get. A server from before this parameter ignores it, as it ignores any unknown parameter, so a client SHOULD also check each result itself and drop those that don't match.

**Why page numbers, not cursors.** Catalogs are small (thousands, not millions) and change slowly. With page numbers every page has a stable URL, so it caches and revalidates with an ETag like any file, and a client can show "120 results" and know how far it got. The weakness of page numbers, results shifting when something is published between two requests, is harmless here: the order is total (above), and a client drops an id it already showed.

### 6.3 Extension document

`GET <extension>` with `{id}` replaced returns that extension's index entry (§3.2) with **every** version, newest first, including yanked ones marked `"yanked": true`. Package, manifest, README, changelog and icon resources are exactly what `index.json` lists. An unknown id gets a `404` with code `not_found`.

Clients use it for the detail page, to plan installs and to check installed extensions for updates, so they never need the whole index.

### 6.4 Categories

`GET <categories>` returns the categories with the number of entries in each, counting what search would list without filters:

```json
{ "categories": [{ "id": "hooks", "displayName": "Hooks", "count": 5 }] }
```

### 6.5 Caching

- Every API response SHOULD carry a strong `ETag` and answer `If-None-Match` with `304`, like files (§4).
- The root document and the categories SHOULD carry `Cache-Control: max-age=300`. Search responses and extension documents SHOULD carry a short `max-age`, 60 seconds or less, because publishing changes them. Clients keep search responses in memory only.
- An extension document changes when a version is published or yanked; the files it points to never change.

### 6.6 Errors and rate limits

Errors use the shape in §4, `{"error": {"code", "message"}}`, with these codes:

| Status | Code | When |
|---|---|---|
| 400 | `bad_request` | A parameter (or a rating's body, §6.8) has a value the server can't use. |
| 404 | `not_found` | No such extension, version or path. |
| 405 | `method_not_allowed` | A method the path doesn't take (`POST` to a search, `GET` to a ratings resource). Carries `Allow`. |
| 413 | `payload_too_large` | A rating's body over 4 KB. |
| 429 | `rate_limited` | Too many requests. Carries `Retry-After` (seconds). |
| 5xx | `internal`, `unavailable` | Server trouble. |

A server MAY limit how often a client calls the API, and SHOULD limit posted ratings more strictly than reads (the reference server allows 30 a minute per IP address, besides its 600 API requests). It SHOULD NOT limit plain file downloads more strictly than an ordinary static host would. A client that gets a `429` MUST NOT call that source's API again before `Retry-After` has passed, and shows the source's last results or its error meanwhile. A client SHOULD debounce searches typed by a person (Muon waits 200 ms).

### 6.7 Publishing (informative)

How extensions get into a source is up to the source. The reference server ([`tools/marketplace/`](../tools/marketplace/)) accepts `POST <base>/publish` with a `.tgz` body and a publisher token (`Authorization: Bearer <token>`). It checks the package with the same rules as `validate` (§5), refuses a version that already exists (`409`, `conflict`), and yanks with `POST <base>/extensions/<id>/<version>/yank` (`unyank` reverses it). Its README has the details.

### 6.8 Ratings (1.1, optional)

A source MAY take star ratings. It advertises them with `capabilities.ratings` (§6.1), a resource template such as `extensions/{id}/ratings`, and lists each extension's summary as `rating` in index entries, search items and extension documents (§3.2). A source without it never shows ratings, and clients show nothing for its entries: no empty stars.

**Rating.** `POST <ratings>` with `Content-Type: application/json` and a body of at most 4 KB:

```json
{ "stars": 4, "version": "1.1.0", "client": "3f1c9a52-7d0e-4b8a-9c61-2f5e8d4a7b10" }
```

| Field | Rules |
|---|---|
| `stars` | An integer from 1 to 5. |
| `version` | A published version of the extension, the one the user runs. Yanked versions are allowed: installed copies keep working (§3.6). |
| `client` | An opaque install id, `^[A-Za-z0-9-]{8,64}$`. Muon sends a UUID-shaped id of its own for each source (Privacy, below). |

The server answers `200` with the extension's new summary and this client's stars, `Cache-Control: no-store`:

```json
{ "rating": { "average": 4.6, "count": 129 }, "stars": 4 }
```

A rating is **idempotent per client**: rating again replaces that client's earlier rating, so the count doesn't change. The summary covers every client's latest rating, across versions. Errors use §6.6: `400 bad_request` for a body that isn't valid JSON or breaks the rules above, `404 not_found` for an unknown extension or version, `413 payload_too_large`, `429 rate_limited`, and `405` for methods other than `POST`. Ratings need no account or token; a server that wants one MAY refuse with `401` and its own scheme, which Muon shows as an error.

**Reading your own rating** (optional). `GET <ratings>/mine?client=<id>` answers `200` with `{"stars": 4}`, or `{"stars": null}` when that client hasn't rated the extension, with `Cache-Control: no-store`. A missing or invalid `client` gets `400`, an unknown extension `404`. A server without it answers `404`, and clients fall back to what they sent themselves.

**Search.** `sort=rating` ranks by the Bayesian average in §6.2.

**Privacy.** The `client` id exists so a re-rating replaces the earlier one instead of counting twice. It identifies an installation, never a person:

- Muon makes a random UUID in `~/.muon/install-id` on the user's first rating, not derived from the user's email, account, machine or anything else. Before that rating there is no id, and Muon sends nothing.
- Each source gets its own `client` id, derived from that random id and the source's URL, so two sources can't tell that their ratings came from one installation. The random id itself is never sent.
- Muon sends a source's id only to that source, only if it advertises `ratings`, and only when the user rates, or when the detail page of an extension the user rated on that source asks for this installation's own stars (`mine`). Muon remembers which extensions it rated on which source, and asks about no others. The rating control's tooltip says so: "Your rating is sent to <source> with a random id used only there".
- Muon rates an extension only when it was installed from that source, or to change a rating it gave there before.
- Sources SHOULD treat the id as a pseudonym: keep it only to replace re-ratings, never publish it, and not combine it with request logs to identify people. Deleting `~/.muon/install-id` starts new pseudonyms everywhere; earlier ratings stay counted under the old ones.

## 7. Client behavior (informative)

This is how Muon uses sources. It isn't required for conformance, but it explains the design.

- **Several sources.** Settings hold a list of sources (`extensions.marketplaces`). The browse list merges every enabled source, and each entry shows the source it comes from.
- **Default sources.** Release builds ship with none until the public https marketplace exists (and signing, §5.2). Dev builds (`debug_assertions`) default to the local development servers: the local marketplace at `http://127.0.0.1:7338/v1` (`pnpm marketplace`), on, and the static mock at `http://127.0.0.1:7337/v1`, off (`preferences::default_marketplaces`). A release build can still add either by hand.
- **Adding a source.** Muon fetches and checks the index first, then shows a one-time trust prompt with the source's `displayName`, URL and extension count. The new source stays off until the user trusts it.
- **Identity.** An extension is identified by its `id` and its source. The same id in two sources is two entries. An installed extension records its source and is updated **only from that source**; Muon never switches sources silently.
- **Version choice.** The newest version that isn't yanked and whose `engines.muon` range includes the running Muon.
- **Search** runs locally over the cached index of a static source. For each search term, an entry scores 100 for an exact id (or name) match, 50 for a display-name prefix, 30 for a word in the display name, 20 for a keyword and 10 for a match in the description; every term must match. Browsing without a query lists `featured` first. This works up to a few thousand entries per source.
- **Skills.** Entries whose offered version lists `skills` show each skill's name and description in the list and on the detail page. The Skills panel's "Browse skills" opens the marketplace filtered to extensions that contribute skills. Installing asks as usual; a skill is instructions, so its consent line is low risk, unless a skill folder holds scripts an agent could run, which the dialog says ("Includes scripts the agent can run"), computed from the package's files.
- **Filtering by contribution.** The Extensions sidebar has a Contributes filter (External agents first, then themes, editor themes, MCP servers, providers, skills, commands, hooks, panels, previews and settings). Muon passes it to servers as `contributes`, checks every result against the version it would offer (so an older server that ignores the parameter shows fewer results, not wrong ones), and applies the same rule to static sources' indexes and to installed extensions' manifests.
- **Sources with the server API** are searched on the server, 50 entries a page, with `muon` set to the running version when the list shows only compatible extensions. Details, install plans and update checks use the extension document. Muon never downloads their `index.json`.
- **Paging across sources.** The list is one stream merged from every enabled source. Each source keeps its own order (the server's, or the local search's), and the merge is a k-way merge of the sources' heads: for each slot it takes the best head by the list's sort. For `relevance` with text, heads are compared by the local score above, so scores from different servers never need to agree; when browsing, by `featured` position and then downloads; for the other sorts, by their field. Ties go to the source listed first. The cursor for "load more" is how many entries have been taken from each source so far. Filling a page of 50 never needs more than the next 50 entries of any one source, which is at most two server pages, and the second one usually comes from the in-memory cache. Results are correct and in order whatever page size the servers use, and nothing is skipped or repeated as long as the sources don't change between requests. A source that fails is left out of that page and shows its error.
- **Ratings.** Each entry shows its own source's rating, "★ 4.6 (128)", since sources rate independently; the detail page also lists other sources' ratings of the same id, each labelled by source. With "Top rated", Muon sends `sort=rating` to sources with `ratings` and `sort=name` to others (their entries are all unrated), sorts static indexes the same way, and merges heads by the §6.2 score computed from `average × count`. "Your rating" appears for an extension installed from a source that takes ratings, or rated there before; a rating goes to the install's source with the installed version (§6.8, Privacy).
- **Updates.** Muon refetches the index of each source it has installed from, and offers an update when a newer compatible version is listed. If the update's `permissions` include ids the user hasn't granted, it asks again, highlighting the new ones.

## 8. Tools

From the repository root (Node 20 or later, no dependencies):

```sh
# Run a marketplace with the server API, publishing and yanking (http://127.0.0.1:7338/v1)
node tools/marketplace/cli.mjs serve
node tools/marketplace/cli.mjs publish path/to/my-extension

# Pack one extension folder into <out>/extensions/<id>/<version>/ and print its index entry
node tools/mock-marketplace/pack.mjs path/to/my-extension --out my-marketplace

# Check a marketplace (a folder or a URL), a package, or an extension folder
node tools/mock-marketplace/validate.mjs https://extensions.example.com/v1
node tools/mock-marketplace/validate.mjs my-marketplace
node tools/mock-marketplace/validate.mjs my-extension-1.0.0.tgz
node tools/mock-marketplace/validate.mjs path/to/my-extension

# Build a whole marketplace from a folder of extension folders and serve it
node tools/mock-marketplace/build.mjs --extensions my-extensions --catalog catalog.json --out site/v1
node tools/mock-marketplace/server.mjs --root site --port 7337
```

`pack` prints a version entry. Add it to the extension's `versions` (newest first) in your `index.json`, or let `build.mjs` write the whole index for you.

To publish skills, make a **skill pack**: an extension with only `contributes.skills`. `pack --skills` turns a folder of skill folders (each with a `SKILL.md`) into one, writing its `muon-extension.json` and a README, then packs it; `cli.mjs publish --skills` does the same and uploads it:

```sh
node tools/mock-marketplace/pack.mjs --skills path/to/my-skills --id acme.my-skills --out my-marketplace
node tools/marketplace/cli.mjs publish --skills path/to/my-skills --id acme.my-skills
```

## 9. Conformance checklist

There are two levels. A **static source** conforms when every item under *Hosting*, *Index* and *Each version* holds; that is all `muon-marketplace/1` asks. A **server source** also meets every item under *Server API* (1.1). `validate.mjs` checks everything except the items marked *(manual)*; given a URL, it also checks the server level when the source advertises the API.

**Hosting**
- [ ] The base URL uses https (or http on a loopback host), with no credentials, query or fragment.
- [ ] `GET <base>/index.json` returns the index, at most 8 MB.
- [ ] Every resource the index names can be fetched with a plain GET, and redirects go only to https. *(manual for redirects)*
- [ ] Files carry a strong `ETag`, and `If-None-Match` gets a `304`. *(manual)*
- [ ] `index.json` carries `Cache-Control: max-age`. *(manual)*
- [ ] Published versions never change. *(manual)*

**Index**
- [ ] It validates against `schemas/marketplace-index.schema.json`, with `schemaVersion: 1`.
- [ ] Extension ids are valid and unique, and `publisher.id` is each id's publisher part.
- [ ] Every `featured` id is listed, and entries' categories appear in `categories`.
- [ ] Versions are valid semver, newest first, without duplicates, and each `engines.muon` is a readable range.
- [ ] Resources are relative paths that stay under the base URL, or absolute https URLs without credentials.

**Each version**
- [ ] The package is at most 20 MB, its length equals `size`, and its SHA-256 equals `sha256`.
- [ ] The package holds only files and directories, with safe relative paths, at most 100 MB and 5,000 entries unpacked.
- [ ] `muon-extension.json` is at the package root and validates against `schemas/muon-extension.schema.json`.
- [ ] The manifest's `id`, `version` and `engines.muon` match the entry and the version.
- [ ] The published `manifest` resource equals the manifest inside the package.
- [ ] `permissions` and `contributes` equal what §3.4 computes from the manifest.
- [ ] `skills`, when listed, equals what §3.4 computes from the package (1.2).

**Server API (1.1)**
- [ ] `GET <base>/` returns a root document (§6.1) with `schemaVersion: 1` and `capabilities.search` and `capabilities.extension`, and every capability resolves under the rules of §2.
- [ ] `index.json` is still served and conforms at the static level, without yanked versions.
- [ ] Search with no parameters returns `items`, `total`, `page: 1` and `pageSize: 20`; `pageSize=500` is served as 50.
- [ ] Walking `nextPage` from page 1 lists every entry of `index.json` exactly once, and each item equals its `index.json` entry.
- [ ] `q`, `category`, `publisher`, `contributes` and `muon` filter as §6.2 says, and every `sort` gives a total order.
- [ ] `contributes` matches entries whose offered version counts at least one of the listed kinds, a comma-separated list matches any of them, and an unknown kind matches nothing.
- [ ] `nextPage` is absent on the last page, and a page past the end has no items.
- [ ] Bad parameters get `400` with code `bad_request`.
- [ ] `<extension>` returns every version, newest first, yanked ones flagged, and `404` with `not_found` for an unknown id.
- [ ] API responses carry a strong `ETag` and answer `If-None-Match` with `304`.
- [ ] Rate limits answer `429` with `Retry-After`. *(manual)*

**Ratings (1.1, optional)**: only for sources that advertise `capabilities.ratings`.
- [ ] `capabilities.ratings` contains `{id}` and resolves under the rules of §2.
- [ ] Every `rating` has an `average` from 1 to 5 with one decimal and a `count` of at least 1, and is left out for extensions without ratings; index entries, search items and documents agree.
- [ ] `POST <ratings>` with a valid body answers `200` with `rating` and `stars`; posting again from the same `client` replaces the rating and leaves `count` unchanged. *(manual: `validate.mjs` never posts)*
- [ ] Bodies with `stars` outside 1–5 or not an integer, a bad `client`, or invalid JSON get `400 bad_request`; an unknown extension or version gets `404 not_found`; other methods get `405`. *(manual)*
- [ ] `sort=rating` orders rated entries by the §6.2 score, then unrated ones, as a total order.
- [ ] If `<ratings>/mine` is served, it answers `{"stars": n}` or `{"stars": null}` with `Cache-Control: no-store`. *(manual)*
- [ ] Posted ratings are rate-limited, with `429` and `Retry-After`. *(manual)*

## 10. Changes

- **1.2** (2026-12-07): an optional `skills` list on versions (§3.3, §3.4), so clients can show a skill pack's skills before installing it. The reference tools compute it, and `pack --skills` makes a skill pack from a folder of skills. Backward compatible: `schemaVersion` stays `1`, and 1.1 sources conform without it.
- **1.1** (2026-12-05): optional star ratings (§6.8): `rating` on entries, the `ratings` capability, `sort=rating` with a Bayesian average, and the install-id privacy rules. The optional server API (§6): discovery through a root document or `capabilities` in the index, server-side search with page numbers, extension documents, category counts, its caching, errors and rate limits. The `contributes` search filter, over the counts versions already carry (no new index field). Yanked versions (§3.6). A server conformance level. Backward compatible: `schemaVersion` stays `1`, and 1.0 clients keep using `index.json`.
- **1** (2026-12-05): the first version.
