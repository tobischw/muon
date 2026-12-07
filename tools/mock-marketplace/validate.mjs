#!/usr/bin/env node
// Check a marketplace, a package or an extension folder against
// muon-marketplace/1 (docs/marketplace-protocol.md).
//
//   node tools/mock-marketplace/validate.mjs                  the built mock (dist/v1)
//   node tools/mock-marketplace/validate.mjs <dir | url>      a marketplace: <dir>/index.json or <url>/index.json
//   node tools/mock-marketplace/validate.mjs <file.tgz>       one package
//   node tools/mock-marketplace/validate.mjs <folder>         one extension source folder
//
// For a marketplace, every version's package is fetched too (skip with
// --shallow): size and sha256 must match, the archive must be safe, and its
// manifest must equal the one published next to it. A URL whose root document
// advertises the server API (1.1, §6) is also checked at the server level.
// Exits 1 on any problem.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { contributesAny, offeredVersion, parseKinds } from "./lib/contributes.mjs";
import { computePermissions, countContributions, loadExtension, MANIFEST_FILE } from "./lib/manifest.mjs";
import { listedSkills } from "./lib/skills.mjs";
import { LIMITS } from "./lib/protocol.mjs";
import { deepEqual, loadSchema, validate, validateDef } from "./lib/schema.mjs";
import { compareVersions, isValidRange, parseVersion, satisfies } from "./lib/semver.mjs";
import { readTarGz } from "./lib/tar.mjs";
import { sha256 } from "./pack.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const indexSchema = loadSchema("marketplace-index.schema.json");
const apiSchema = loadSchema("marketplace-api.schema.json");
/** Small, so walking pages crosses several page boundaries even in a small catalog. */
const WALK_PAGE_SIZE = 7;

/** Problems with the marketplace at `base` (a folder or an http(s) URL). */
export async function validateMarketplace(base, { deep = true } = {}) {
  const source = resourceLoader(base);
  let index;
  try {
    const bytes = await source.load("index.json", LIMITS.indexBytes);
    index = JSON.parse(bytes.toString("utf8"));
  } catch (error) {
    return [`index.json: ${error.message}`];
  }
  const problems = validate(indexSchema, index).map((p) => `index.json${p.slice(1)}`);
  if (problems.length > 0) return problems;
  problems.push(...indexRules(index));
  if (deep) {
    for (const entry of index.extensions) {
      for (const version of entry.versions) {
        problems.push(...(await versionProblems(source, entry, version)).map((p) => `${entry.id} ${version.version}: ${p}`));
      }
    }
  }
  return problems;
}

/** Rules beyond the schema. */
function indexRules(index) {
  const problems = [];
  const ids = new Set();
  const categories = new Set((index.categories ?? []).map((c) => c.id));
  for (const entry of index.extensions) {
    const where = `extensions[${entry.id}]`;
    if (ids.has(entry.id)) problems.push(`${where}: listed twice`);
    ids.add(entry.id);
    if (entry.publisher.id !== entry.id.split(".")[0]) problems.push(`${where}.publisher.id: must be "${entry.id.split(".")[0]}"`);
    for (const category of entry.categories) {
      if (categories.size > 0 && !categories.has(category)) problems.push(`${where}.categories: "${category}" isn't in the index's categories`);
    }
    if (entry.icon && !entry.icon.startsWith("lucide:")) problems.push(...resourceProblems(`${where}.icon`, entry.icon));
    const seen = new Set();
    entry.versions.forEach((version, i) => {
      const at = `${where}.versions[${i}]`;
      if (!parseVersion(version.version)) problems.push(`${at}.version: "${version.version}" isn't semver`);
      else if (i > 0 && parseVersion(entry.versions[i - 1].version) && compareVersions(entry.versions[i - 1].version, version.version) <= 0) {
        problems.push(`${at}: versions must be listed newest first, without duplicates`);
      }
      if (seen.has(version.version)) problems.push(`${at}: ${version.version} is listed twice`);
      seen.add(version.version);
      if (!isValidRange(version.engines.muon)) problems.push(`${at}.engines.muon: can't read "${version.engines.muon}"`);
      for (const key of ["download", "manifest", "readme", "changelog"]) {
        if (version[key]) problems.push(...resourceProblems(`${at}.${key}`, version[key]));
      }
    });
  }
  for (const id of index.featured ?? []) if (!ids.has(id)) problems.push(`featured: "${id}" isn't listed`);
  return problems;
}

/** A resource is a relative path without `..`, or an https URL without credentials. */
function resourceProblems(where, resource) {
  if (/^[a-z][a-z0-9+.-]*:/i.test(resource)) {
    let url;
    try {
      url = new URL(resource);
    } catch {
      return [`${where}: "${resource}" isn't a URL`];
    }
    if (url.username || url.password) return [`${where}: URLs can't carry credentials`];
    if (url.protocol !== "https:" && !(url.protocol === "http:" && isLoopback(url.hostname))) {
      return [`${where}: absolute URLs must use https`];
    }
    return [];
  }
  if (resource.startsWith("/") || resource.split("/").includes("..")) return [`${where}: "${resource}" must stay under the source URL`];
  return [];
}

async function versionProblems(source, entry, version) {
  let archive;
  let published;
  try {
    archive = await source.load(version.download, LIMITS.archiveBytes);
    published = JSON.parse((await source.load(version.manifest, LIMITS.indexBytes)).toString("utf8"));
  } catch (error) {
    return [error.message];
  }
  const problems = [];
  if (archive.length !== version.size) problems.push(`size is ${version.size} in the index, but the package has ${archive.length} bytes`);
  if (sha256(archive) !== version.sha256) problems.push(`sha256 mismatch: the index says ${version.sha256}, the package is ${sha256(archive)}`);
  const pkg = packageReport(archive);
  problems.push(...pkg.problems);
  if (!pkg.manifest) return problems;
  if (!deepEqual(pkg.manifest, published)) problems.push(`the published ${MANIFEST_FILE} differs from the one in the package`);
  if (pkg.manifest.id !== entry.id) problems.push(`the package is ${pkg.manifest.id}, not ${entry.id}`);
  if (pkg.manifest.version !== version.version) problems.push(`the package is version ${pkg.manifest.version}`);
  if (pkg.manifest.engines?.muon !== version.engines.muon) problems.push(`engines.muon is "${pkg.manifest.engines?.muon}" in the package`);
  if (pkg.permissions && !deepEqual(pkg.permissions, [...version.permissions].sort())) {
    problems.push(`permissions should be ${JSON.stringify(pkg.permissions)}`);
  }
  if (pkg.contributes && !deepEqual(pkg.contributes, version.contributes)) {
    problems.push(`contributes should be ${JSON.stringify(pkg.contributes)}`);
  }
  // Optional (1.2): a source either lists every skill as §3.4 says, or none.
  if (pkg.skills && version.skills !== undefined && !deepEqual(pkg.skills, version.skills)) {
    problems.push(`skills should be ${JSON.stringify(pkg.skills)}`);
  }
  return problems;
}

/** Check one .tgz: safe entries, a valid manifest at the root, computed fields. */
export function packageReport(archive) {
  if (archive.length > LIMITS.archiveBytes) return { problems: [`larger than ${LIMITS.archiveBytes} bytes`] };
  const { entries, problems } = readTarGz(archive, LIMITS);
  if (problems.length > 0) return { problems };
  if (!entries.some((e) => e.type === "file" && e.path === MANIFEST_FILE)) {
    return { problems: [`${MANIFEST_FILE} must be at the archive root`] };
  }
  const dir = mkdtempSync(join(tmpdir(), "muon-validate-"));
  try {
    for (const entry of entries) {
      const path = join(dir, entry.path);
      if (entry.type === "dir") mkdirSync(path, { recursive: true });
      else {
        mkdirSync(dirname(path), { recursive: true });
        writeFileSync(path, entry.data);
      }
    }
    return folderReport(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Check one extension source folder. A valid folder's report also carries its files. */
export function folderReport(folder) {
  const { manifest, files, problems } = loadExtension(folder);
  if (!manifest || problems.length > 0) return { manifest, problems };
  const readFile = (path) => files.find((f) => f.path === path).data;
  return {
    manifest,
    files,
    problems,
    permissions: computePermissions(manifest, readFile, files),
    contributes: countContributions(manifest),
    skills: listedSkills(manifest, readFile),
  };
}

/** The root document of a source with the server API (§6.1), or null for a static source. */
export async function discoverApi(base) {
  try {
    const response = await fetch(baseDirectory(base), { headers: { Accept: "application/json" } });
    if (!response.ok) return null;
    const root = await response.json();
    const { capabilities } = root ?? {};
    return root?.schemaVersion === 1 && typeof capabilities?.search === "string" && typeof capabilities?.extension === "string" ? root : null;
  } catch {
    return null;
  }
}

/** Problems with the server API at `base`, given its root document (§9, "Server API"). */
export async function validateServerApi(base, root) {
  const problems = validateDef(apiSchema, "rootDocument", root).map((p) => `root document${p.slice(1)}`);
  if (problems.length > 0) return problems;
  for (const [name, value] of Object.entries(root.capabilities)) {
    problems.push(...resourceProblems(`capabilities.${name}`, value.replaceAll("{id}", "publisher.name")));
  }
  if (problems.length > 0) return problems;
  const at = (resource) => new URL(resource, baseDirectory(base));
  const searchUrl = (params = {}) => withParams(at(root.capabilities.search), params);
  const { status, body: index } = await getJson(at("index.json"));
  if (status !== 200 || !Array.isArray(index?.extensions)) return ["index.json: can't be read, so the API can't be compared with it"];
  for (const entry of index.extensions) {
    if (entry.versions.some((v) => v.yanked)) problems.push(`index.json: ${entry.id} lists a yanked version`);
  }
  problems.push(...(await searchProblems(searchUrl, index.extensions, Boolean(root.capabilities.ratings))));

  const extensionUrl = (id) => at(root.capabilities.extension.replaceAll("{id}", encodeURIComponent(id)));
  for (const entry of index.extensions) problems.push(...(await documentProblems(await getJson(extensionUrl(entry.id)), entry)));
  const unknown = await getJson(extensionUrl("no-such-publisher.no-such-extension"));
  if (unknown.status !== 404 || unknown.body?.error?.code !== "not_found") {
    problems.push(`extension document for an unknown id: expected 404 not_found, got ${unknown.status}`);
  }

  if (root.capabilities.categories) {
    const categories = await getJson(at(root.capabilities.categories));
    problems.push(...responseProblems("categories", categories, "categoriesResponse"));
    for (const { id, count } of categories.body?.categories ?? []) {
      const expected = index.extensions.filter((e) => e.categories.includes(id)).length;
      if (count !== expected) problems.push(`categories: ${id} counts ${count}, but index.json lists ${expected}`);
    }
  }

  const revalidated = [at(""), searchUrl(), ...index.extensions.slice(0, 1).map((entry) => extensionUrl(entry.id))];
  for (const url of revalidated) problems.push(...(await revalidationProblems(url)));
  return problems;
}

/**
 * Search (§6.2): defaults, the page size cap, every sort and filter, and bad
 * parameters. `rated`: the source has ratings, so `sort=rating` must work too.
 */
async function searchProblems(searchUrl, entries, rated) {
  const first = await getJson(searchUrl());
  const problems = responseProblems("search", first, "searchResponse");
  if (first.status === 200 && (first.body.page !== 1 || first.body.pageSize !== 20)) {
    problems.push(`search: without parameters it should serve page 1 with pageSize 20, not page ${first.body.page} with ${first.body.pageSize}`);
  }
  const capped = await getJson(searchUrl({ pageSize: 500 }));
  if (capped.body?.pageSize !== 50) problems.push(`search: pageSize=500 should be served as 50, got ${capped.body?.pageSize}`);
  if (problems.length > 0) return problems;

  const sorts = ["relevance", "downloads", "updated", "name", ...(rated ? ["rating"] : [])];
  for (const sort of sorts) {
    problems.push(...(await walkProblems(searchUrl, { sort }, entries)));
  }
  for (const category of new Set(entries.flatMap((e) => e.categories))) {
    problems.push(...(await walkProblems(searchUrl, { category }, entries.filter((e) => e.categories.includes(category)))));
  }
  for (const publisher of new Set(entries.map((e) => e.publisher.id))) {
    problems.push(...(await walkProblems(searchUrl, { publisher }, entries.filter((e) => e.publisher.id === publisher))));
  }
  const runsOn = (entry, muon) => entry.versions.some((v) => isValidRange(v.engines.muon) && satisfies(muon, v.engines.muon));
  for (const muon of ["0.0.1", "99.0.0"]) {
    problems.push(...(await walkProblems(searchUrl, { muon }, entries.filter((e) => runsOn(e, muon)))));
  }
  const kinds = [...new Set(entries.flatMap((e) => Object.keys(offeredVersion(e)?.contributes ?? {})))].sort();
  for (const contributes of [...kinds, kinds.slice(0, 2).join(","), "noSuchKind"]) {
    problems.push(...(await walkProblems(searchUrl, { contributes }, entries.filter((e) => contributesAny(e, parseKinds(contributes))))));
  }
  problems.push(...(await queryProblems(searchUrl, entries)));

  for (const params of [{ sort: "nonsense" }, { page: 0 }, { pageSize: 0 }, { page: "two" }, { muon: "not-a-version" }]) {
    const response = await getJson(searchUrl(params));
    if (response.status !== 400 || response.body?.error?.code !== "bad_request") {
      problems.push(`search?${new URLSearchParams(params)}: expected 400 bad_request, got ${response.status} ${response.body?.error?.code ?? ""}`.trim());
    }
  }
  return problems;
}

/**
 * Walk `nextPage` from page 1: every expected entry exactly once, equal to
 * its index.json entry, and nothing past the last page.
 */
async function walkProblems(searchUrl, params, expected) {
  const where = `search?${new URLSearchParams(params)}`;
  const { items, total, lastPage, problems } = await readAllPages(searchUrl, params);
  if (problems.length > 0) return problems;
  if (total !== expected.length) return [`${where}: total is ${total}, expected ${expected.length}`];
  const byId = new Map(expected.map((entry) => [entry.id, entry]));
  const counts = new Map();
  for (const item of items) counts.set(item.id, (counts.get(item.id) ?? 0) + 1);
  for (const entry of expected) {
    if (counts.get(entry.id) !== 1) problems.push(`${where}: ${entry.id} is listed ${counts.get(entry.id) ?? 0} times across the pages`);
  }
  for (const item of items) {
    if (!byId.has(item.id)) problems.push(`${where}: ${item.id} shouldn't be listed`);
    else if (!deepEqual(item, byId.get(item.id))) problems.push(`${where}: ${item.id} differs from its index.json entry`);
  }
  const pastEnd = await getJson(searchUrl({ ...params, page: lastPage + 1, pageSize: WALK_PAGE_SIZE }));
  if (pastEnd.body?.items?.length !== 0 || pastEnd.body?.nextPage !== undefined) {
    problems.push(`${where}: page ${lastPage + 1}, past the end, should have no items and no nextPage`);
  }
  return problems;
}

/**
 * `q`: the first word of an entry's name finds it, every result contains the
 * term in a field §6.2 names, and a term nothing contains leaves no results.
 */
async function queryProblems(searchUrl, entries) {
  const problems = [];
  for (const entry of entries.slice(0, 5)) {
    const q = entry.displayName.toLowerCase().split(/[^\p{L}\p{N}]+/u).find(Boolean);
    if (!q) continue;
    const { items, problems: walk } = await readAllPages(searchUrl, { q });
    problems.push(...walk);
    if (walk.length > 0) continue;
    if (!items.some((item) => item.id === entry.id)) problems.push(`search?q=${q}: doesn't find ${entry.id}`);
    for (const item of items) {
      const fields = [item.displayName, item.id, ...(item.keywords ?? []), item.publisher.id, item.publisher.displayName, item.description];
      if (!fields.join("\n").toLowerCase().includes(q)) problems.push(`search?q=${q}: ${item.id} doesn't contain "${q}"`);
    }
    const unmatched = await getJson(searchUrl({ q: `${q} zqxjkvw` }));
    if (unmatched.body?.total !== 0) problems.push(`search?q=${q} zqxjkvw: every term must match, but it lists ${unmatched.body?.total} entries`);
  }
  return problems;
}

/** Every page of a search, following `nextPage` from page 1 in small pages. */
async function readAllPages(searchUrl, params) {
  const where = `search?${new URLSearchParams(params)}`;
  const items = [];
  for (let page = 1; ; ) {
    const response = await getJson(searchUrl({ ...params, page, pageSize: WALK_PAGE_SIZE }));
    const problems = responseProblems(`${where} page ${page}`, response, "searchResponse");
    if (problems.length > 0) return { problems };
    items.push(...response.body.items);
    const { total, nextPage } = response.body;
    if (nextPage === undefined) {
      if (items.length !== total) return { problems: [`${where}: the last page, ${page}, ends after ${items.length} of ${total} entries`] };
      return { items, total, lastPage: page, problems: [] };
    }
    if (nextPage !== page + 1 || items.length >= total) return { problems: [`${where}: page ${page} has nextPage ${nextPage} after ${items.length} of ${total} entries`] };
    page = nextPage;
  }
}

/** An extension document: every version newest first, and the index entry once yanked ones are left out. */
function documentProblems(response, entry) {
  const where = `extension document ${entry.id}`;
  const problems = responseProblems(where, response, "extensionDocument");
  if (problems.length > 0) return problems;
  const document = response.body;
  if (document.id !== entry.id) return [`${where}: has id ${document.id}`];
  document.versions.forEach((version, i) => {
    if (i > 0 && compareVersions(document.versions[i - 1].version, version.version) <= 0) {
      problems.push(`${where}: versions must be newest first, without duplicates`);
    }
  });
  const installable = document.versions.filter((v) => !v.yanked);
  if (!deepEqual(installable, entry.versions)) problems.push(`${where}: its versions that aren't yanked differ from index.json's`);
  return problems;
}

/** API responses carry a strong ETag and answer If-None-Match with 304 (§6.5). */
async function revalidationProblems(url) {
  const response = await fetch(url);
  const etag = response.headers.get("etag");
  if (!etag || etag.startsWith("W/")) return [`${url}: no strong ETag`];
  const again = await fetch(url, { headers: { "If-None-Match": etag } });
  return again.status === 304 ? [] : [`${url}: If-None-Match with its ETag got ${again.status}, not 304`];
}

function responseProblems(where, response, def) {
  if (response.status !== 200) return [`${where}: HTTP ${response.status}${response.body?.error ? ` (${response.body.error.message})` : ""}`];
  return validateDef(apiSchema, def, response.body).map((p) => `${where}${p.slice(1)}`);
}

async function getJson(url) {
  const response = await fetch(url, { headers: { Accept: "application/json" } });
  let body = null;
  try {
    body = await response.json();
  } catch {
    // Reported by the caller through the status or the schema.
  }
  return { status: response.status, body };
}

function withParams(url, params) {
  const result = new URL(url);
  for (const [key, value] of Object.entries(params)) result.searchParams.set(key, String(value));
  return result;
}

/** A source URL as a directory, which resources resolve against. */
function baseDirectory(base) {
  return base.replace(/\/index\.json$/, "").replace(/\/?$/, "/");
}

/** Reads paths relative to a marketplace folder or URL, with a size cap. */
function resourceLoader(base) {
  if (/^https?:\/\//.test(base)) {
    const root = baseDirectory(base);
    return {
      async load(resource, maxBytes) {
        const url = new URL(resource, root);
        const response = await fetch(url, { redirect: "follow" });
        if (!response.ok) throw new Error(`GET ${url}: HTTP ${response.status}`);
        const bytes = Buffer.from(await response.arrayBuffer());
        if (bytes.length > maxBytes) throw new Error(`GET ${url}: larger than ${maxBytes} bytes`);
        return bytes;
      },
    };
  }
  const root = resolve(base.replace(/[/\\]index\.json$/, ""));
  return {
    async load(resource, maxBytes) {
      if (/^https?:\/\//.test(resource)) return resourceLoader(dirname(resource)).load(resource.split("/").pop(), maxBytes);
      const path = join(root, ...resource.split("/"));
      if (!existsSync(path)) throw new Error(`${resource} doesn't exist`);
      if (statSync(path).size > maxBytes) throw new Error(`${resource} is larger than ${maxBytes} bytes`);
      return readFileSync(path);
    },
  };
}

function isLoopback(host) {
  return host === "localhost" || host === "[::1]" || /^127\.\d+\.\d+\.\d+$/.test(host);
}

async function main() {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: { shallow: { type: "boolean", default: false } } });
  const target = positionals[0] ?? join(HERE, "dist", "v1");
  let problems;
  let what;
  let level = "muon-marketplace/1";
  if (/^https?:\/\//.test(target) || existsSync(join(target, "index.json")) || target.endsWith("index.json")) {
    what = `marketplace ${target}`;
    problems = await validateMarketplace(target, { deep: !values.shallow });
    const root = /^https?:\/\//.test(target) ? await discoverApi(target) : null;
    if (root) {
      level = "muon-marketplace/1.1 (server)";
      problems.push(...(await validateServerApi(target, root)));
    }
  } else if (target.endsWith(".tgz")) {
    what = `package ${target}`;
    problems = packageReport(readFileSync(target)).problems;
  } else if (existsSync(join(target, MANIFEST_FILE))) {
    what = `extension folder ${target}`;
    problems = folderReport(target).problems;
  } else {
    console.error(`${target}: not a marketplace (no index.json), a .tgz or an extension folder`);
    process.exit(2);
  }
  if (problems.length === 0) {
    console.log(`ok: ${what} conforms to ${level}`);
    return;
  }
  console.error(`${what} has ${problems.length} problem(s):`);
  for (const problem of problems) console.error(`  ${problem}`);
  process.exit(1);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}
