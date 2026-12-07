#!/usr/bin/env node
// Pack an extension folder for a muon-marketplace/1 source.
//
//   node tools/mock-marketplace/pack.mjs <folder> [--out <marketplace root>] [--published-at <RFC 3339>]
//   node tools/mock-marketplace/pack.mjs --skills <folder of skills> --id <publisher.name>
//        [--version 1.0.0] [--name <display name>] [--description <text>] [--publisher <name>] [--out …]
//
// Writes <out>/extensions/<id>/<version>/ with the .tgz, the manifest, and the
// README, CHANGELOG and icon when present, then prints the index entry for
// that version (paths relative to <out>) and its sha256. Packing is
// deterministic: the same folder always gives the same bytes.
//
// With --skills, the folder is a set of skill folders (each with a SKILL.md,
// directly or under skills/): its muon-extension.json, with only
// contributes.skills, and a README are written first, making it a skill pack.

import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";

import { computePermissions, countContributions, loadExtension, MANIFEST_FILE } from "./lib/manifest.mjs";
import { archiveName, LIMITS, versionDir } from "./lib/protocol.mjs";
import { writeSkillPack } from "./lib/skill-pack.mjs";
import { listedSkills } from "./lib/skills.mjs";
import { writeTarGz } from "./lib/tar.mjs";

/**
 * Check and pack `folder`. Throws with every problem when it isn't valid.
 * @returns {{manifest: object, archive: Buffer, sha256: string, permissions: string[], contributes: object, assets: Record<string, Buffer>}}
 */
export function packExtension(folder) {
  const { manifest, files, problems } = loadExtension(folder);
  if (problems.length > 0) {
    throw new Error(`${folder} isn't a valid extension:\n  ${problems.join("\n  ")}`);
  }
  const archive = writeTarGz([
    ...directoriesOf(files).map((path) => ({ path, type: "dir" })),
    ...files.map((f) => ({ path: f.path, type: "file", data: f.data, executable: f.executable })),
  ]);
  if (archive.length > LIMITS.archiveBytes) throw new Error(`${folder}: the archive is larger than ${LIMITS.archiveBytes} bytes`);
  return packedVersion(manifest, files, archive);
}

/**
 * A version ready to publish, from a valid manifest, the package's files and
 * the archive itself. Shared by `packExtension` and servers that accept
 * uploaded packages.
 */
export function packedVersion(manifest, files, archive) {
  const readFile = (path) => files.find((f) => f.path === path).data;
  const hasFile = (path) => files.some((f) => f.path === path);
  const assets = { [MANIFEST_FILE]: readFile(MANIFEST_FILE) };
  const readme = manifest.readme ?? "README.md";
  const changelog = manifest.changelog ?? "CHANGELOG.md";
  if (hasFile(readme)) assets["README.md"] = readFile(readme);
  if (hasFile(changelog)) assets["CHANGELOG.md"] = readFile(changelog);
  if (manifest.icon && !manifest.icon.startsWith("lucide:")) assets[`icon.${manifest.icon.split(".").pop()}`] = readFile(manifest.icon);
  return {
    manifest,
    archive,
    sha256: sha256(archive),
    permissions: computePermissions(manifest, readFile, files),
    contributes: countContributions(manifest),
    skills: listedSkills(manifest, readFile),
    assets,
  };
}

/** Write a packed version's files under `root` (a marketplace's base folder). */
export function writePacked(root, packed) {
  const { id, version } = packed.manifest;
  const dir = join(root, versionDir(id, version));
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, archiveName(id, version)), packed.archive);
  for (const [name, data] of Object.entries(packed.assets)) writeFileSync(join(dir, name), data);
}

/** The index's version entry for a packed version, with relative paths. */
export function versionEntry(packed, publishedAt) {
  const { id, version, engines } = packed.manifest;
  const dir = versionDir(id, version);
  const entry = {
    version,
    engines: { muon: engines.muon },
    publishedAt,
    size: packed.archive.length,
    sha256: packed.sha256,
    download: `${dir}/${archiveName(id, version)}`,
    manifest: `${dir}/${MANIFEST_FILE}`,
  };
  if (packed.assets["README.md"]) entry.readme = `${dir}/README.md`;
  if (packed.assets["CHANGELOG.md"]) entry.changelog = `${dir}/CHANGELOG.md`;
  entry.permissions = packed.permissions;
  entry.contributes = packed.contributes;
  if (packed.skills.length > 0) entry.skills = packed.skills;
  return entry;
}

/** The entry-level icon: `lucide:<name>` as is, or the packed icon file. */
export function iconResource(packed) {
  const { id, version, icon } = packed.manifest;
  if (!icon || icon.startsWith("lucide:")) return icon;
  const name = Object.keys(packed.assets).find((n) => n.startsWith("icon."));
  return `${versionDir(id, version)}/${name}`;
}

export function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function directoriesOf(files) {
  const dirs = new Set();
  for (const { path } of files) {
    const parts = path.split("/");
    for (let i = 1; i < parts.length; i++) dirs.add(parts.slice(0, i).join("/"));
  }
  return [...dirs];
}

/** Make `folder` a skill pack (see `writeSkillPack`) and pack it. Throws with what's wrong. */
export function packSkills(folder, options) {
  const { problems } = writeSkillPack(folder, options);
  if (problems.length > 0) throw new Error(`${folder} isn't a skill pack yet:\n  ${problems.join("\n  ")}`);
  return packExtension(folder);
}

function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      out: { type: "string", default: "." },
      "published-at": { type: "string", default: new Date().toISOString().replace(/\.\d+Z$/, "Z") },
      skills: { type: "boolean", default: false },
      id: { type: "string" },
      version: { type: "string" },
      name: { type: "string" },
      description: { type: "string" },
      publisher: { type: "string" },
    },
  });
  if (positionals.length !== 1) {
    console.error("usage: node pack.mjs <extension folder> [--out <marketplace root>] [--published-at <RFC 3339>]");
    console.error("       node pack.mjs --skills <folder of skills> --id <publisher.name> [--version] [--name] [--description] [--publisher] [--out]");
    process.exit(2);
  }
  const folder = resolve(positionals[0]);
  const { id, version, name, description, publisher } = values;
  const packed = values.skills ? packSkills(folder, { id, version, name, description, publisher }) : packExtension(folder);
  writePacked(resolve(values.out), packed);
  console.log(JSON.stringify(versionEntry(packed, values["published-at"]), null, 2));
  console.error(`packed ${packed.manifest.id} ${packed.manifest.version}: ${packed.archive.length} bytes, sha256 ${packed.sha256}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
