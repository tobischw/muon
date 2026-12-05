// The marketplace's data dir: plain JSON and files, no database.
//
//   <data>/marketplace.json                  name, displayName, categories, featured, verifiedPublishers
//   <data>/publisher-token                   the publishing secret, mode 0600 (token.mjs)
//   <data>/extensions/<id>.json              one record per extension: downloads and every version
//   <data>/packages/<id>/<version>/<file>    the .tgz, muon-extension.json, README.md, CHANGELOG.md, icon
//   <data>/ratings/<id>.json                 one rating per client: {"<client>": {stars, version, at}}
//
// Records and ratings live in memory and are written atomically on every
// change, except download counts, which are batched (see countDownload).

import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve, sep } from "node:path";

import { archiveName } from "../../mock-marketplace/lib/protocol.mjs";
import { compareVersions, parseVersion } from "../../mock-marketplace/lib/semver.mjs";
import { iconResource, packedVersion, versionEntry } from "../../mock-marketplace/pack.mjs";
import { packageReport } from "../../mock-marketplace/validate.mjs";
import { writeJsonAtomic } from "./files.mjs";
import { ApiError } from "./http.mjs";
import { SAMPLE_PREFIX, sampleRatings, summarize } from "./ratings.mjs";

const DATA_ENV = "MUON_MARKETPLACE_DATA";
const DEFAULT_DATA_DIR = join(homedir(), ".muon-marketplace");

const EXTENSION_ID = /^[a-z0-9][a-z0-9-]{0,38}\.[a-z0-9][a-z0-9-]{0,63}$/;
const PUBLISHER_ID = /^[a-z0-9][a-z0-9-]{0,38}$/;
/** Published file names: no separators and no leading dot, so a name can't leave its version's folder. */
const FILE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;

const SETTINGS_FILE = "marketplace.json";
const DOWNLOAD_FLUSH_MS = 5000;

/** The categories muon-extension.schema.json allows, in display order. */
const CATEGORIES = [
  ["hooks", "Hooks"],
  ["tools", "Tools"],
  ["commands", "Commands"],
  ["skills", "Skills"],
  ["providers", "Providers"],
  ["themes", "Themes"],
  ["writing", "Writing"],
  ["previews", "Previews"],
  ["permissions", "Permissions"],
  ["panels", "Panels"],
  ["other", "Other"],
].map(([id, displayName]) => ({ id, displayName }));

const DEFAULT_SETTINGS = {
  name: "muon-local",
  displayName: "Muon Marketplace (local)",
  categories: CATEGORIES,
  featured: [],
  verifiedPublishers: [],
};

/** The data dir from a `--data` flag, $MUON_MARKETPLACE_DATA or the default, in that order. */
export function dataDirFrom(flag) {
  return resolve(flag ?? process.env[DATA_ENV] ?? DEFAULT_DATA_DIR);
}

export class Store {
  /** Open (and on first use, create) the data dir. */
  static open(dataDir, { flushDelayMs = DOWNLOAD_FLUSH_MS } = {}) {
    mkdirSync(join(dataDir, "extensions"), { recursive: true });
    mkdirSync(join(dataDir, "packages"), { recursive: true });
    mkdirSync(join(dataDir, "ratings"), { recursive: true });
    const settingsPath = join(dataDir, SETTINGS_FILE);
    if (!existsSync(settingsPath)) writeJsonAtomic(settingsPath, DEFAULT_SETTINGS);
    return new Store(dataDir, { ...DEFAULT_SETTINGS, ...readJson(settingsPath) }, readRecords(dataDir), readRatings(dataDir), flushDelayMs);
  }

  constructor(dataDir, settings, records, ratings, flushDelayMs) {
    this.dataDir = dataDir;
    this.settings = settings;
    this.recordsById = new Map(records.map((record) => [record.id, record]));
    /** Extension id to `{client: {stars, version, at}}`. */
    this.ratingsById = ratings;
    this.flushDelayMs = flushDelayMs;
    this.unsavedDownloads = new Set();
    this.flushTimer = null;
    /** Bumped on every change, including downloads, so derived views know when to rebuild. */
    this.revision = 0;
    /** The last change to what index.json lists, which becomes its `generatedAt`. */
    this.changedAt = [rfc3339(statSync(join(dataDir, SETTINGS_FILE)).mtime), ...records.map((r) => r.changedAt)].sort().pop();
  }

  /** Every record, sorted by id. */
  records() {
    return [...this.recordsById.values()].sort((a, b) => (a.id < b.id ? -1 : 1));
  }

  /**
   * Check and store an uploaded package. `publishedAt` and `downloads` exist
   * for importing history (seeding); `downloads` only applies to a new extension.
   * @returns the new version's index entry
   */
  publish(archive, { publishedAt = now(), downloads = 0 } = {}) {
    const report = packageReport(archive);
    if (report.problems.length > 0) {
      throw new ApiError(422, "invalid_package", `The package has ${report.problems.length} problem(s)`, { details: { problems: report.problems } });
    }
    const { id, version, categories } = report.manifest;
    const record = this.recordsById.get(id) ?? { id, downloads, versions: [] };
    if (record.versions.some((v) => v.entry.version === version)) {
      throw new ApiError(409, "conflict", `${id} ${version} is already published. Published versions never change; publish a new version.`);
    }
    const unknown = categories.filter((category) => !this.settings.categories.some((c) => c.id === category));
    if (unknown.length > 0) {
      throw new ApiError(422, "invalid_package", `Unknown categories: ${unknown.join(", ")}`, {
        details: { problems: unknown.map((c) => `categories: "${c}" isn't one of this marketplace's categories`) },
      });
    }
    const packed = packedVersion(report.manifest, report.files, archive);
    this.writePackage(packed);
    const published = { entry: versionEntry(packed, publishedAt), listing: listingOf(packed) };
    record.versions = [...record.versions, published].sort((a, b) => compareVersions(b.entry.version, a.entry.version));
    this.saveChanged(record);
    return published.entry;
  }

  /** Yank or unyank a version (docs/marketplace-protocol.md §3.6). Returns its entry, flagged. */
  setYanked(id, version, yanked, reason) {
    const record = this.recordsById.get(id);
    const published = record?.versions.find((v) => v.entry.version === version);
    if (!published) throw new ApiError(404, "not_found", `${id} ${version} isn't published here`);
    if (yanked) published.yanked = { at: now(), ...(reason ? { reason } : {}) };
    else delete published.yanked;
    this.saveChanged(record);
    return yanked ? { ...published.entry, yanked: true } : published.entry;
  }

  /** Replace `featured` and/or `verifiedPublishers` in marketplace.json. */
  updateSettings(patch) {
    const allowed = { featured: EXTENSION_ID, verifiedPublishers: PUBLISHER_ID };
    for (const [key, value] of Object.entries(patch)) {
      if (!Object.hasOwn(allowed, key)) throw new ApiError(400, "bad_request", `Only ${Object.keys(allowed).join(" and ")} can be changed, not ${key}`);
      if (!Array.isArray(value) || !value.every((item) => typeof item === "string" && allowed[key].test(item))) {
        throw new ApiError(400, "bad_request", `${key} must be a list of ${key === "featured" ? "extension" : "publisher"} ids`);
      }
    }
    const next = { ...this.settings, ...patch };
    // Unchanged lists (seeding again) leave the index, and so its ETag, alone.
    if (JSON.stringify(next) === JSON.stringify(this.settings)) return this.settings;
    this.settings = next;
    writeJsonAtomic(join(this.dataDir, SETTINGS_FILE), this.settings);
    this.changed();
    return this.settings;
  }

  /**
   * Count one download. Counts are saved in batches a few seconds apart, not
   * on every request, and on close; a crash loses at most that window.
   */
  countDownload(id) {
    const record = this.recordsById.get(id);
    if (!record) return;
    record.downloads += 1;
    this.revision += 1;
    this.unsavedDownloads.add(id);
    if (!this.flushTimer) {
      this.flushTimer = setTimeout(() => this.flush(), this.flushDelayMs);
      this.flushTimer.unref();
    }
  }

  /** An extension's rating summary (ratings.mjs `summarize`), or null when nobody rated it. */
  ratingSummary(id) {
    return summarize(this.ratingsById.get(id));
  }

  /**
   * Record a client's rating of a published version (yanked ones too: installed
   * copies keep working). Rating again replaces the client's earlier rating.
   * @returns {{rating: {average: number, count: number}, stars: number}}
   */
  rate(id, { stars, version, client }) {
    const record = this.recordOf(id);
    if (!record.versions.some((v) => v.entry.version === version)) throw new ApiError(404, "not_found", `${id} ${version} isn't published here`);
    this.saveRatings(id, { ...this.ratingsById.get(id), [client]: { stars, version, at: now() } });
    const { average, count } = this.ratingSummary(id);
    return { rating: { average, count }, stars };
  }

  /** A client's stars for an extension, or null when it hasn't rated it. */
  ratingOf(id, client) {
    this.recordOf(id);
    return this.ratingsById.get(id)?.[client]?.stars ?? null;
  }

  /**
   * Replace an extension's sample ratings (clients starting with `sample-`)
   * with `distribution`, `{"5": n, …}`, leaving real ratings alone. Nothing is
   * written when the samples are already that, so seeding twice changes nothing.
   * @returns {{rating: {average: number, count: number} | null, samples: number}}
   */
  setSampleRatings(id, distribution) {
    const record = this.recordOf(id);
    const samples = sampleRatings(distribution);
    const current = this.ratingsById.get(id) ?? {};
    const real = Object.entries(current).filter(([client]) => !client.startsWith(SAMPLE_PREFIX));
    const same =
      Object.keys(current).length - real.length === samples.length && samples.every(({ client, stars }) => current[client]?.stars === stars);
    if (!same) {
      const version = (record.versions.find((v) => !v.yanked) ?? record.versions[0]).entry.version;
      const at = now();
      const sampled = samples.map(({ client, stars }) => [client, { stars, version, at }]);
      this.saveRatings(id, Object.fromEntries([...real, ...sampled]));
    }
    const summary = this.ratingSummary(id);
    return { rating: summary && { average: summary.average, count: summary.count }, samples: samples.length };
  }

  /** The path of a published version's file, or null. Never leaves the packages folder. */
  packageFile(id, version, name) {
    if (!EXTENSION_ID.test(id) || !parseVersion(version) || !FILE_NAME.test(name)) return null;
    // Only listed versions: a folder can outlive a publish that failed before its record was saved.
    if (!this.recordsById.get(id)?.versions.some((v) => v.entry.version === version)) return null;
    const root = join(this.dataDir, "packages");
    const path = join(root, id, version, name);
    if (!path.startsWith(root + sep) || !existsSync(path) || !statSync(path).isFile()) return null;
    return path;
  }

  flush() {
    clearTimeout(this.flushTimer);
    this.flushTimer = null;
    for (const id of this.unsavedDownloads) this.saveRecord(this.recordsById.get(id));
    this.unsavedDownloads.clear();
  }

  close() {
    this.flush();
  }

  /** Write the version's files to a staging folder, then move it into place in one rename. */
  writePackage(packed) {
    const { id, version } = packed.manifest;
    const extensionDir = join(this.dataDir, "packages", id);
    mkdirSync(extensionDir, { recursive: true });
    const staging = join(extensionDir, `.staging-${randomBytes(6).toString("hex")}`);
    mkdirSync(staging);
    writeFileSync(join(staging, archiveName(id, version)), packed.archive);
    for (const [name, data] of Object.entries(packed.assets)) writeFileSync(join(staging, name), data);
    const target = join(extensionDir, version);
    // Left by a publish that stopped before saving its record, so nobody can have downloaded it.
    rmSync(target, { recursive: true, force: true });
    renameSync(staging, target);
  }

  recordOf(id) {
    const record = this.recordsById.get(id);
    if (!record) throw new ApiError(404, "not_found", `No extension ${id}`);
    return record;
  }

  /** Ratings change what entries show but not what's published, so they leave `changedAt` alone. */
  saveRatings(id, ratings) {
    writeJsonAtomic(join(this.dataDir, "ratings", `${id}.json`), ratings);
    this.ratingsById.set(id, ratings);
    this.revision += 1;
  }

  saveChanged(record) {
    record.changedAt = now();
    this.recordsById.set(record.id, record);
    this.saveRecord(record);
    this.changed();
  }

  saveRecord(record) {
    writeJsonAtomic(join(this.dataDir, "extensions", `${record.id}.json`), record);
    this.unsavedDownloads.delete(record.id);
  }

  changed() {
    this.revision += 1;
    this.changedAt = now();
  }
}

/** The records in a data dir, without opening it for writing (for `list`). */
export function readRecords(dataDir) {
  const dir = join(dataDir, "extensions");
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((name) => name.endsWith(".json"))
    .sort()
    .map((name) => readJson(join(dir, name)));
}

/** Every extension's ratings, by id. */
function readRatings(dataDir) {
  const dir = join(dataDir, "ratings");
  return new Map(
    readdirSync(dir)
      .filter((name) => name.endsWith(".json"))
      .map((name) => [name.slice(0, -".json".length), readJson(join(dir, name))]),
  );
}

/** What an entry shows about the extension, taken from one version's manifest. */
function listingOf(packed) {
  const { manifest } = packed;
  const icon = iconResource(packed);
  return {
    displayName: manifest.displayName,
    description: manifest.description,
    publisher: manifest.publisher?.displayName ?? manifest.id.split(".")[0],
    categories: manifest.categories,
    keywords: manifest.keywords ?? [],
    ...(icon ? { icon } : {}),
  };
}

function readJson(path) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    throw new Error(`${path}: ${error.message}`);
  }
}

function now() {
  return rfc3339(new Date());
}

/** RFC 3339 in UTC, to the second, so timestamps also sort as text. */
function rfc3339(date) {
  return date.toISOString().replace(/\.\d+Z$/, "Z");
}
