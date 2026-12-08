// Reading an extension source folder: its manifest checked against
// docs/schemas/muon-extension.schema.json plus the rules a schema can't
// express, the files it would pack, and the `permissions` and `contributes`
// summaries an index lists (docs/marketplace-protocol.md, "Computed fields").

import { existsSync, lstatSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";

import { loadSchema, validate } from "./schema.mjs";
import { isValidRange } from "./semver.mjs";
import { LIMITS } from "./protocol.mjs";
import { skillProblems } from "./skills.mjs";

export const MANIFEST_FILE = "muon-extension.json";
const CLAUDE_PLUGIN_FILE = join(".claude-plugin", "plugin.json");

/** Never packed: editor and VCS litter. */
const IGNORED_NAMES = new Set([".DS_Store", ".git", "node_modules", "Thumbs.db"]);

const manifestSchema = loadSchema("muon-extension.schema.json");

/** A folder that's a Claude Code plugin rather than a Muon extension. */
export function isClaudeCodePlugin(folder) {
  return !existsSync(join(folder, MANIFEST_FILE)) && existsSync(join(folder, CLAUDE_PLUGIN_FILE));
}

/**
 * Load and check an extension folder.
 * @returns {{manifest: object | null, files: {path: string, data: Buffer, executable: boolean}[], problems: string[]}}
 */
export function loadExtension(folder) {
  const manifestPath = join(folder, MANIFEST_FILE);
  if (!existsSync(manifestPath)) return { manifest: null, files: [], problems: [`${MANIFEST_FILE} is missing`] };
  let manifest;
  try {
    manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  } catch (error) {
    return { manifest: null, files: [], problems: [`${MANIFEST_FILE} isn't valid JSON: ${error.message}`] };
  }
  const files = listFiles(folder);
  const problems = validate(manifestSchema, manifest).map((p) => p.replace(/^\$\.?/, "") || "manifest");
  if (problems.length === 0) problems.push(...semanticProblems(manifest, folder, files));
  return { manifest, files, problems };
}

/** Rules beyond the schema (docs/extensions-design.md §4–§6). */
function semanticProblems(manifest, folder, files) {
  const problems = [];
  const [publisher, name] = manifest.id.split(".");
  const settingPrefix = `${camelName(name)}.`;
  const c = manifest.contributes;
  const has = (path) => files.some((f) => f.path === path || f.path.startsWith(`${path}/`));
  const requireFile = (where, path) => {
    if (!has(path)) problems.push(`${where}: ${path} doesn't exist`);
  };

  if (publisher === "muon") problems.push(`id: the "muon." publisher is reserved for bundled extensions`);
  if (!isValidRange(manifest.engines.muon)) problems.push(`engines.muon: can't read the range "${manifest.engines.muon}"`);
  if (manifest.icon && !manifest.icon.startsWith("lucide:")) {
    requireFile("icon", manifest.icon);
    if (has(manifest.icon) && statSync(join(folder, manifest.icon)).size > LIMITS.iconBytes) {
      problems.push(`icon: larger than ${LIMITS.iconBytes} bytes`);
    }
  }
  for (const key of ["readme", "changelog", "main"]) if (manifest[key]) requireFile(key, manifest[key]);
  if (Object.keys(c).length === 0 && !manifest.main) problems.push("contributes: empty, and there's no main page");

  (c.skills ?? []).forEach((dir, i) => requireFile(`contributes.skills[${i}]`, `${dir}/SKILL.md`));
  problems.push(...skillProblems(manifest, (path) => files.find((f) => f.path === path).data));
  (c.providers ?? []).forEach((path, i) => requireFile(`contributes.providers[${i}]`, path));
  (c.writingStyles ?? []).forEach((s, i) => requireFile(`contributes.writingStyles[${i}].file`, s.file));
  (c.panels ?? []).forEach((p, i) => requireFile(`contributes.panels[${i}].entry`, p.entry));
  (c.previews ?? []).forEach((p, i) => p.entry && requireFile(`contributes.previews[${i}].entry`, p.entry));
  const settingKeys = new Set((c.settings ?? []).map((s) => s.key));
  (c.settings ?? []).forEach((s, i) => {
    if (!s.key.startsWith(settingPrefix)) problems.push(`contributes.settings[${i}].key: must start with "${settingPrefix}"`);
  });
  (c.instructions ?? []).forEach((instruction, i) => {
    requireFile(`contributes.instructions[${i}].file`, instruction.file);
    if (has(instruction.file) && statSync(join(folder, instruction.file)).size > LIMITS.instructionBytes) {
      problems.push(`contributes.instructions[${i}].file: larger than ${LIMITS.instructionBytes} bytes`);
    }
    if (instruction.when && !settingKeys.has(instruction.when.setting)) {
      problems.push(`contributes.instructions[${i}].when.setting: "${instruction.when.setting}" isn't one of this extension's settings`);
    }
  });
  const commandIds = new Set((c.commands ?? []).map((command) => command.id));
  const panelIds = new Set((c.panels ?? []).map((panel) => panel.id));
  const slashNames = new Set();
  (c.commands ?? []).forEach((command, i) => {
    if (command.panel && !panelIds.has(command.panel)) problems.push(`contributes.commands[${i}].panel: no panel "${command.panel}"`);
    if (command.code && !manifest.main) problems.push(`contributes.commands[${i}].code: needs a main page`);
    if (command.slash !== undefined) {
      if (!command.prompt) problems.push(`contributes.commands[${i}].slash: only prompt commands go under /`);
      else if (slashNames.has(command.slash)) problems.push(`contributes.commands[${i}].slash: used twice`);
      slashNames.add(command.slash);
    }
  });
  // `when` clauses follow the schema's pattern (`$defs.when`); here, what they run must exist.
  for (const [menu, items] of Object.entries(c.menus ?? {})) {
    items.forEach((item, i) => {
      if (!commandIds.has(item.command)) problems.push(`contributes.menus.${menu}[${i}].command: no command "${item.command}"`);
    });
  }
  const markIds = new Set();
  (c.threadMarks ?? []).forEach((mark, i) => {
    if (markIds.has(mark.id)) problems.push(`contributes.threadMarks[${i}].id: used twice`);
    markIds.add(mark.id);
  });
  (c.composerActions ?? []).forEach((action, i) => {
    if (!commandIds.has(action.command)) problems.push(`contributes.composerActions[${i}].command: no command "${action.command}"`);
  });
  (c.taskListActions ?? []).forEach((action, i) => {
    const command = (c.commands ?? []).find((cmd) => cmd.id === action.command);
    if (!command) problems.push(`contributes.taskListActions[${i}].command: no command "${action.command}"`);
    else if (!command.panel && !command.code) problems.push(`contributes.taskListActions[${i}].command: task list actions run panel or code commands`);
  });
  for (const [event, groups] of Object.entries(c.hooks ?? {})) {
    groups.forEach((group, i) => {
      if (group.matcher === undefined) return;
      try {
        new RegExp(group.matcher);
      } catch (error) {
        problems.push(`contributes.hooks.${event}[${i}].matcher: ${error.message}`);
      }
    });
  }
  problems.push(...sharingProblems(c));
  problems.push(...runnerProfileProblems(c));
  if ((c.statusItems ?? []).length > 0 && manifest.activation !== "startup") {
    problems.push(`contributes.statusItems: needs "activation": "startup" and a main page`);
  }
  const agentIds = new Set();
  (c.externalAgents ?? []).forEach((agent, i) => {
    if (agentIds.has(agent.id)) problems.push(`contributes.externalAgents[${i}].id: "${agent.id}" is used twice`);
    agentIds.add(agent.id);
    if (agent.icon && !agent.icon.startsWith("lucide:")) {
      requireFile(`contributes.externalAgents[${i}].icon`, agent.icon);
      if (has(agent.icon) && statSync(join(folder, agent.icon)).size > LIMITS.agentIconBytes) {
        problems.push(`contributes.externalAgents[${i}].icon: larger than ${LIMITS.agentIconBytes} bytes`);
      }
    }
  });

  const unpacked = files.reduce((sum, f) => sum + f.data.length, 0);
  if (files.length > LIMITS.maxEntries) problems.push(`more than ${LIMITS.maxEntries} files`);
  if (unpacked > LIMITS.maxUnpackedBytes) problems.push(`more than ${LIMITS.maxUnpackedBytes} bytes`);
  return problems;
}

/**
 * Permission ids the extension declares or implies, sorted (§18 "Permission
 * ids and capability groups"). Muon computes the same ids from the manifest
 * and provider files, and adds a hash of each contribution's details (`mcp:fetch#…`);
 * the index lists them without it, so a list renders before download. With
 * the package's `files`, also `skills:scripts` when a skill folder holds a
 * script (docs/marketplace-protocol.md §3.4).
 */
export function computePermissions(manifest, readFile, files = []) {
  const c = manifest.contributes;
  const ids = new Set(manifest.permissions ?? []);
  for (const event of Object.keys(c.hooks ?? {})) {
    ids.add(`commandHooks:${event}`);
    ids.add(`shell:hooks.${event}`);
  }
  for (const server of Object.keys(c.mcpServers ?? {})) ids.add(`mcp:${server}`);
  for (const command of c.commands ?? []) if (command.shell) ids.add(`shell:${command.id}`);
  for (const path of c.providers ?? []) {
    const provider = JSON.parse(readFile(path).toString("utf8"));
    ids.add(`provider:${provider.id}`);
  }
  for (const agent of c.externalAgents ?? []) ids.add(`externalAgent:${agent.id}`);
  for (const team of c.teams ?? []) ids.add(`team:${team.id}`);
  for (const tool of c.providerTools ?? []) ids.add(`providerTool:${typeof tool === "string" ? tool : tool.name}`);
  const implied = {
    skills: c.skills,
    instructions: c.instructions,
    writingStyles: c.writingStyles,
    theme: c.themes,
    editorThemes: c.editorThemes,
    settings: c.settings,
    previews: c.previews,
    presets: c.permissionPresets,
    panels: c.panels,
    modelProfiles: c.modelProfiles,
    sharingPresets: c.sharingPresets,
    runnerProfiles: c.runnerProfiles,
    threadMarks: c.threadMarks,
    menus: Object.values(c.menus ?? {}).flat(),
  };
  for (const [id, list] of Object.entries(implied)) if (list?.length) ids.add(id);
  if ((c.skills ?? []).some((dir) => files.some((f) => f.path.startsWith(`${dir}/`) && isScript(f)))) ids.add("skills:scripts");
  return [...ids].sort();
}

/** File extensions of scripts an agent could run, as Muon tells them (crates/muon-harness/src/skills.rs). */
const SCRIPT_EXTENSIONS = new Set(["sh", "bash", "zsh", "fish", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "php", "ps1", "lua", "swift"]);

/** A script by its extension, or any executable file. */
function isScript(file) {
  const name = file.path.split("/").pop();
  const dot = name.lastIndexOf(".");
  return file.executable || (dot > 0 && SCRIPT_EXTENSIONS.has(name.slice(dot + 1).toLowerCase()));
}

/**
 * `sharingPresets` and `teams` beyond the schema (docs/multiplayer/teams.md): ids used once, a
 * budget only with turns on the host's keys, a team's presets its own, and host keys of 32 bytes.
 */
export function sharingProblems(c) {
  const problems = [];
  const presetIds = new Set();
  (c.sharingPresets ?? []).forEach((preset, i) => {
    if (presetIds.has(preset.id)) problems.push(`contributes.sharingPresets[${i}].id: used twice`);
    presetIds.add(preset.id);
    if (preset.dailyBudget !== undefined && preset.turns === "members") {
      problems.push(`contributes.sharingPresets[${i}].dailyBudget: only applies when turns use this Mac's keys ("turns": "host")`);
    }
  });
  const teamIds = new Set();
  (c.teams ?? []).forEach((team, i) => {
    if (teamIds.has(team.id)) problems.push(`contributes.teams[${i}].id: used twice`);
    teamIds.add(team.id);
    (team.presets ?? []).forEach((id, j) => {
      if (!presetIds.has(id)) problems.push(`contributes.teams[${i}].presets[${j}]: "${id}" isn't one of this extension's sharingPresets`);
    });
    (team.servers ?? []).forEach((server, j) => {
      if (Buffer.from(server.hostKey, "base64url").length !== 32) {
        problems.push(`contributes.teams[${i}].servers[${j}].hostKey: must be an Ed25519 public key: 32 bytes`);
      }
    });
  });
  return problems;
}

/**
 * `runnerProfiles` beyond the schema (docs/remote-runners.md §15): ids used once, a budget only
 * with turns on the runner's keys, and a preset of the extension's own unless it names another's.
 */
export function runnerProfileProblems(c) {
  const problems = [];
  const ids = new Set();
  const presets = new Set((c.sharingPresets ?? []).map((p) => p.id));
  (c.runnerProfiles ?? []).forEach((profile, i) => {
    const field = `contributes.runnerProfiles[${i}]`;
    if (ids.has(profile.id)) problems.push(`${field}.id: used twice`);
    ids.add(profile.id);
    if (profile.dailyBudget !== undefined && profile.turns === "members") {
      problems.push(`${field}.dailyBudget: only applies when turns use the runner's keys ("turns": "host")`);
    }
    const preset = profile.sharingPreset;
    if (preset !== undefined && !preset.includes("/") && !presets.has(preset)) {
      problems.push(`${field}.sharingPreset: "${preset}" isn't one of this extension's sharingPresets`);
    }
  });
  return problems;
}

/** Contribution counts by kind, e.g. `{"themes": 1}`; zero counts are left out. */
export function countContributions(manifest) {
  const counts = {};
  for (const [kind, value] of Object.entries(manifest.contributes)) {
    const count =
      kind === "hooks"
        ? Object.values(value).reduce((sum, groups) => sum + groups.reduce((n, g) => n + g.hooks.length, 0), 0)
        : kind === "menus"
          ? Object.values(value).reduce((sum, items) => sum + items.length, 0)
          : Array.isArray(value)
          ? value.length
          : Object.keys(value).length;
    if (count > 0) counts[kind] = count;
  }
  return counts;
}

/** `web-kit` → `webKit`: the prefix an extension's setting keys take. */
export function camelName(name) {
  return name.replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase());
}

/** Every file to pack, with `/` separators, sorted. Refuses symlinks. */
export function listFiles(folder) {
  const files = [];
  const walk = (dir) => {
    for (const name of readdirSync(dir).sort()) {
      if (IGNORED_NAMES.has(name)) continue;
      const full = join(dir, name);
      const stat = lstatSync(full);
      const path = relative(folder, full).split(sep).join("/");
      if (stat.isSymbolicLink()) throw new Error(`${path} is a symlink; extensions can't contain links`);
      if (stat.isDirectory()) walk(full);
      else if (stat.isFile()) files.push({ path, data: readFileSync(full), executable: (stat.mode & 0o111) !== 0 });
    }
  };
  walk(folder);
  return files;
}
