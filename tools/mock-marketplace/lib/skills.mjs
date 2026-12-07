// Skills in a package: each `contributes.skills` folder's SKILL.md frontmatter, read the way
// Muon reads it (crates/muon-harness/src/skills/frontmatter.rs), for the index's per-version
// `skills` list (docs/marketplace-protocol.md §3.4) and the checks a package must pass.

export const SKILL_FILE = "SKILL.md";

/** The `name` and `description` of a SKILL.md, or null for either it lacks. */
export function parseSkillMd(text) {
  const fields = frontmatterFields(text.replace(/^﻿/, ""));
  const field = (key) => fields.get(key) || null;
  return { name: field("name"), description: field("description") };
}

/** Top-level `key: value` pairs; `>` and `|` blocks and indented continuations joined, lists empty. */
function frontmatterFields(text) {
  const fields = new Map();
  if (!text.startsWith("---")) return fields;
  const end = text.indexOf("\n---", 3);
  if (end < 0) return fields;
  const lines = text.slice(3, end).split("\n");
  for (let i = 0; i < lines.length; ) {
    const line = lines[i++];
    if (/^[ \t]/.test(line) || line.trimStart().startsWith("#")) continue;
    const colon = line.indexOf(":");
    if (colon < 0) continue;
    const more = [];
    while (i < lines.length && (/^[ \t]/.test(lines[i]) || lines[i].trim() === "")) more.push(lines[i++].trim());
    while (more.length > 0 && more.at(-1) === "") more.pop();
    fields.set(line.slice(0, colon).trim(), valueOf(line.slice(colon + 1).trim(), more));
  }
  return fields;
}

function valueOf(head, more) {
  if (["|", "|-", "|+"].includes(head)) return more.join("\n");
  if ([">", ">-", ">+"].includes(head)) return more.join(" ").trim();
  if (more[0]?.startsWith("- ")) return "";
  return [unquote(head), ...more].join(" ").trim();
}

function unquote(value) {
  if (value.length >= 2 && value.startsWith('"') && value.endsWith('"')) return value.slice(1, -1).replaceAll('\\"', '"').replaceAll("\\\\", "\\");
  if (value.length >= 2 && value.startsWith("'") && value.endsWith("'")) return value.slice(1, -1).replaceAll("''", "'");
  return value;
}

/**
 * The version's skills for the index: `{ name, description }` per `contributes.skills` folder, in
 * manifest order. `readFile(path)` returns a packaged file's bytes.
 */
export function listedSkills(manifest, readFile) {
  return (manifest.contributes.skills ?? []).map((dir) => {
    const { name, description } = parseSkillMd(readFile(`${dir}/${SKILL_FILE}`).toString("utf8"));
    return { name, description };
  });
}

/** What Muon refuses in a package's skills: SKILL.md without a name or description, a name used twice. */
export function skillProblems(manifest, readFile) {
  const problems = [];
  const names = new Set();
  (manifest.contributes.skills ?? []).forEach((dir, i) => {
    const where = `contributes.skills[${i}]`;
    let text;
    try {
      text = readFile(`${dir}/${SKILL_FILE}`).toString("utf8");
    } catch {
      return; // Reported as a missing file.
    }
    const { name, description } = parseSkillMd(text);
    if (!name || !description) problems.push(`${where}: SKILL.md needs a name and a description in its frontmatter`);
    else if (names.has(name)) problems.push(`${where}: another skill is also named "${name}"`);
    if (name) names.add(name);
  });
  return problems;
}
