// Shared helpers for the demo extension tests: run a hook script the way
// Muon does (JSON on stdin, cwd = the worktree) and make throwaway projects.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const EXTENSIONS_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../extensions");

export function extensionDir(name, version = "1.0.0") {
  return path.join(EXTENSIONS_DIR, `muon-samples.${name}@${version}`);
}

export function readManifest(name) {
  return JSON.parse(fs.readFileSync(path.join(extensionDir(name), "muon-extension.json"), "utf8"));
}

/** Demos that became built-in extensions live with the app's resources, as `muon.<name>`. */
export const BUNDLED_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../../src-tauri/resources/extensions");

export function bundledDir(name) {
  return path.join(BUNDLED_DIR, `muon.${name}`);
}

export function readBundledManifest(name) {
  return JSON.parse(fs.readFileSync(path.join(bundledDir(name), "muon-extension.json"), "utf8"));
}

/** Common hook input fields plus the event's own. */
export function hookInput(cwd, event, fields = {}) {
  return {
    session_id: fields.session_id ?? `thread-${process.pid}-${Math.random().toString(36).slice(2, 10)}`,
    agent_id: "agent-1",
    project_id: "project-1",
    cwd,
    hook_event_name: event,
    ...fields,
  };
}

/**
 * Run a hook script with `input` on stdin.
 * @returns {{ code: number, stdout: string, stderr: string, json: object | null }}
 */
export function runHook(script, input, { args = [], env = {}, cwd = input.cwd } = {}) {
  const result = spawnSync(process.execPath, [script, ...args], {
    cwd,
    input: JSON.stringify(input),
    encoding: "utf8",
    env: { ...process.env, ...env },
    timeout: 60_000,
  });
  let json = null;
  try {
    json = result.stdout.trim() ? JSON.parse(result.stdout) : null;
  } catch {
    json = null;
  }
  return { code: result.status, stdout: result.stdout, stderr: result.stderr, json };
}

/** A temp folder with `files` (path to contents), removed after the test. */
export function tempProject(t, files = {}) {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "muon-demo-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  writeFiles(dir, files);
  return dir;
}

export function writeFiles(dir, files) {
  for (const [name, contents] of Object.entries(files)) {
    const file = path.join(dir, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, contents);
  }
}

/** `git init` with one commit of everything in `dir`. */
export function gitInit(dir) {
  const git = (...args) => {
    const r = spawnSync("git", args, { cwd: dir, encoding: "utf8" });
    if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr}`);
  };
  git("init", "-q", "-b", "main");
  git("-c", "user.email=t@example.com", "-c", "user.name=t", "add", "-A");
  git("-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "init", "--allow-empty");
}

/** Every file a manifest names exists inside the extension folder. */
export function assertManifestFilesExist(assert, name) {
  const dir = extensionDir(name);
  const manifest = readManifest(name);
  const c = manifest.contributes;
  const paths = [
    ...(c.skills ?? []).map((p) => path.join(p, "SKILL.md")),
    ...(c.providers ?? []),
    ...(c.instructions ?? []).map((i) => i.file),
    ...(c.writingStyles ?? []).map((s) => s.file),
  ];
  for (const groups of Object.values(c.hooks ?? {})) {
    for (const group of groups) {
      for (const hook of group.hooks) {
        for (const [, rel] of hook.command.matchAll(/\$MUON_EXTENSION_PATH\/([^"' ]+)/g)) paths.push(rel);
      }
    }
  }
  for (const rel of paths) assert.ok(fs.existsSync(path.join(dir, rel)), `${name}: ${rel} exists`);
  assert.ok(fs.existsSync(path.join(dir, "README.md")), `${name}: README.md exists`);
}

/** Muon's environment variable for a setting (`subst::setting_env_name`). */
export function settingEnvName(key) {
  return `MUON_SETTING_${key.replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/[^A-Za-z0-9]/g, "_").toUpperCase()}`;
}

/** The settings a hook command or provider references are declared, with the extension's prefix. */
export function assertSettingsDeclared(assert, name, prefix) {
  const manifest = readManifest(name);
  const declared = (manifest.contributes.settings ?? []).map((s) => s.key);
  for (const key of declared) assert.ok(key.startsWith(`${prefix}.`), `${key} starts with ${prefix}.`);
  const text = JSON.stringify(manifest.contributes);
  for (const [, key] of text.matchAll(/\$\{setting:([^}]+)\}/g)) assert.ok(declared.includes(key), `${key} is declared`);
  const envNames = new Set(declared.map(settingEnvName));
  for (const [variable] of text.matchAll(/MUON_SETTING_[A-Z0-9_]+/g)) assert.ok(envNames.has(variable), `${variable} is a declared setting`);
  assert.doesNotMatch(text, /'\$MUON_/, "environment variables are double-quoted, so the shell expands them");
}
