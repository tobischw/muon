// Skill packs: an extension made from a folder of skills, with only `contributes.skills`, so a
// skill or a set of them can be published like any extension (docs/skills.md).

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { MANIFEST_FILE } from "./manifest.mjs";
import { parseSkillMd, SKILL_FILE } from "./skills.mjs";

/**
 * The skill folders a skill pack's folder holds: its own subfolders with a SKILL.md, or those of
 * its `skills/` folder when it has one (Claude Code plugins keep them there). Paths are relative.
 */
export function skillFolders(folder) {
  const base = existsSync(join(folder, "skills")) ? "skills" : "";
  return readdirSync(join(folder, base), { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && existsSync(join(folder, base, entry.name, SKILL_FILE)))
    .map((entry) => (base ? `${base}/${entry.name}` : entry.name))
    .sort();
}

/** `release-skills` → `Release skills`. */
function humanize(name) {
  const words = name.replace(/-/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** "a, b and c". */
function listNames(names) {
  return names.length <= 1 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** At most `max` characters, cut at a word with an ellipsis. */
function clip(text, max) {
  if (text.length <= max) return text;
  const cut = text.slice(0, max - 1);
  return `${cut.slice(0, cut.lastIndexOf(" ") > 0 ? cut.lastIndexOf(" ") : cut.length)}…`;
}

/**
 * Turn a folder of skills into a skill pack: write its `muon-extension.json`, with only
 * `contributes.skills`, and a README listing the skills unless it has one. An existing manifest
 * keeps its fields; its skills list, and whatever `options` give, are replaced.
 *
 * @param {string} folder
 * @param {{id?: string, version?: string, name?: string, description?: string, publisher?: string}} options
 * @returns {{manifest: object, skills: {name: string, description: string}[], problems: string[]}}
 */
export function writeSkillPack(folder, options = {}) {
  const manifestPath = join(folder, MANIFEST_FILE);
  const existing = existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, "utf8")) : null;
  const id = options.id ?? existing?.id;
  if (!id) throw new Error(`${folder}: give the pack an id with --id <publisher>.<name>`);
  const dirs = skillFolders(folder);
  if (dirs.length === 0) throw new Error(`${folder} has no skill folders (each needs a ${SKILL_FILE})`);
  const skills = dirs.map((dir) => ({ dir, ...parseSkillMd(readFileSync(join(folder, dir, SKILL_FILE), "utf8")) }));
  const problems = skills
    .filter((s) => !s.name || !s.description)
    .map((s) => `${s.dir}/${SKILL_FILE} needs a name and a description in its frontmatter`);
  if (problems.length > 0) return { manifest: null, skills: [], problems };

  const [publisher, name] = id.split(".");
  const names = skills.map((s) => s.name);
  const manifest = {
    $schema: "https://muon.dev/schemas/extension-v1.json",
    manifestVersion: 1,
    id,
    version: "1.0.0",
    engines: { muon: ">=0.1.0" },
    displayName: clip(humanize(name ?? id), 40),
    description: clip(`Skills: ${listNames(names)}.`, 200),
    icon: "lucide:wand-sparkles",
    categories: ["skills"],
    keywords: [...new Set(names)].filter((n) => /^[a-z0-9-]{1,32}$/.test(n)).slice(0, 10),
    publisher: { displayName: options.publisher ?? publisher },
    ...existing,
    contributes: { ...existing?.contributes, skills: skills.map((s) => s.dir) },
  };
  if (options.version) manifest.version = options.version;
  if (options.name) manifest.displayName = options.name;
  if (options.description) manifest.description = options.description;
  if (options.publisher) manifest.publisher = { ...manifest.publisher, displayName: options.publisher };
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);

  const readme = join(folder, manifest.readme ?? "README.md");
  if (!existsSync(readme)) writeFileSync(readme, skillPackReadme(manifest, skills));
  return { manifest, skills: skills.map(({ name, description }) => ({ name, description })), problems: [] };
}

/** A README naming the pack's skills and how to start one. */
export function skillPackReadme(manifest, skills) {
  const rows = skills.map((s) => `| \`/${s.name}\` | ${s.description.replaceAll("|", "\\|")} |`);
  return [
    `# ${manifest.displayName}`,
    "",
    manifest.description,
    "",
    "| Skill | What it does |",
    "|---|---|",
    ...rows,
    "",
    "Agents load a skill when a task matches its description. To start one yourself, type its name after `/` in the composer.",
    "",
  ].join("\n");
}
