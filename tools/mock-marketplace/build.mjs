#!/usr/bin/env node
// Build the mock marketplace: pack every folder in extensions/ into
// dist/v1/extensions/<id>/<version>/ and write dist/v1/index.json, with
// categories, featured ids, download counts and publish dates from
// catalog.json. Any invalid extension fails the build.
//
//   node tools/mock-marketplace/build.mjs [--extensions <dir>] [--catalog <file>] [--out <dir>]

import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { isClaudeCodePlugin } from "./lib/manifest.mjs";
import { SCHEMA_VERSION } from "./lib/protocol.mjs";
import { compareVersions } from "./lib/semver.mjs";
import { iconResource, packExtension, versionEntry, writePacked } from "./pack.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));

/**
 * Pack every extension folder and write the index under `outDir`.
 * @returns {{index: object, skipped: string[]}}
 */
export function buildMarketplace({ extensionsDir, catalog, outDir }) {
  const folders = readdirSync(extensionsDir, { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .map((d) => d.name)
    .sort();
  const skipped = [];
  const packedById = new Map();
  const problems = [];
  for (const folder of folders) {
    const path = join(extensionsDir, folder);
    if (isClaudeCodePlugin(path)) {
      skipped.push(`${folder} (a Claude Code plugin: install it from its folder)`);
      continue;
    }
    try {
      const packed = packExtension(path);
      const expected = `${packed.manifest.id}@${packed.manifest.version}`;
      if (folder !== expected) throw new Error(`${folder}: the folder must be named ${expected}`);
      packedById.set(packed.manifest.id, [...(packedById.get(packed.manifest.id) ?? []), packed]);
    } catch (error) {
      problems.push(error.message);
    }
  }
  if (problems.length > 0) throw new Error(problems.join("\n"));

  rmSync(outDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  const extensions = [...packedById.entries()]
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([id, versions]) => indexEntry(id, versions, catalog, outDir));
  const unknownFeatured = (catalog.featured ?? []).filter((id) => !packedById.has(id));
  if (unknownFeatured.length > 0) throw new Error(`catalog.json features unknown extensions: ${unknownFeatured.join(", ")}`);

  const index = {
    $schema: "https://muon.dev/schemas/marketplace-index-v1.json",
    schemaVersion: SCHEMA_VERSION,
    name: catalog.name,
    displayName: catalog.displayName,
    generatedAt: catalog.generatedAt,
    categories: catalog.categories,
    featured: catalog.featured ?? [],
    extensions,
  };
  writeFileSync(join(outDir, "index.json"), `${JSON.stringify(index, null, 2)}\n`);
  return { index, skipped };
}

function indexEntry(id, versions, catalog, outDir) {
  const meta = catalog.extensions?.[id] ?? {};
  versions.sort((a, b) => compareVersions(b.manifest.version, a.manifest.version));
  const newest = versions[0];
  const publishedAt = (version) => meta.published?.[version] ?? catalog.generatedAt;
  for (const packed of versions) writePacked(outDir, packed);
  const publisher = id.split(".")[0];
  const entry = {
    id,
    displayName: newest.manifest.displayName,
    description: newest.manifest.description,
    publisher: {
      id: publisher,
      displayName: newest.manifest.publisher?.displayName ?? publisher,
      verified: (catalog.verifiedPublishers ?? []).includes(publisher),
    },
    categories: newest.manifest.categories,
    keywords: newest.manifest.keywords ?? [],
    icon: iconResource(newest),
    downloads: meta.downloads ?? 0,
    updatedAt: publishedAt(newest.manifest.version),
    versions: versions.map((packed) => versionEntry(packed, publishedAt(packed.manifest.version))),
  };
  if (!entry.icon) delete entry.icon;
  // The optional per-extension document (docs/marketplace-protocol.md).
  writeFileSync(join(outDir, "extensions", id, "index.json"), `${JSON.stringify(entry, null, 2)}\n`);
  return entry;
}

function main() {
  const { values } = parseArgs({
    options: {
      extensions: { type: "string", default: join(HERE, "extensions") },
      catalog: { type: "string", default: join(HERE, "catalog.json") },
      out: { type: "string", default: join(HERE, "dist", "v1") },
    },
  });
  const catalog = existsSync(values.catalog) ? JSON.parse(readFileSync(values.catalog, "utf8")) : {};
  const { index, skipped } = buildMarketplace({
    extensionsDir: resolve(values.extensions),
    catalog,
    outDir: resolve(values.out),
  });
  const versions = index.extensions.reduce((n, e) => n + e.versions.length, 0);
  console.log(`built ${index.extensions.length} extensions (${versions} versions) into ${values.out}`);
  for (const line of skipped) console.log(`skipped ${line}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(`build failed:\n${error.message}`);
    process.exit(1);
  }
}
