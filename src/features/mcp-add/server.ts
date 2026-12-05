// A Claude Code `.mcp.json` entry: the rules the engine checks before adding one, which secrets it
// names, and what it will run or connect to, in a few words.
import type { JsonValue, McpServerAdd } from "@/lib/protocol";

/** One `mcpServers` entry as written. */
export type McpEntry = { [key: string]: JsonValue };

export const SERVER_NAME = /^[a-zA-Z0-9_-]{1,32}$/;
const SECRET_NAME = /^[A-Za-z0-9_.-]+$/;
const SECRET_REF = /\$\{secret:([A-Za-z0-9_.-]+)\}/g;

/** `${secret:NAME}`, as env and header values name a secret saved in `config.json`. */
export function secretRef(name: string): string {
  return `\${secret:${name}}`;
}

/** A key turned into a secret's name: anything outside `[A-Za-z0-9_.-]` becomes `_`. */
export function secretNameFor(key: string): string {
  const name = key.replace(/[^A-Za-z0-9_.-]/g, "_");
  return SECRET_NAME.test(name) ? name : "SECRET";
}

/** The secrets `text` names, once each. */
export function secretRefs(text: string): string[] {
  return [...new Set([...text.matchAll(SECRET_REF)].map((m) => m[1]))];
}

export function isObject(value: JsonValue | undefined): value is McpEntry {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isHttp(entry: McpEntry): boolean {
  return entry.type === "http" || entry.type === "sse" || (entry.type === undefined && entry.url !== undefined && entry.command === undefined);
}

/** `env` for a command server, `headers` for an HTTP one, as string pairs. */
export function pairs(entry: McpEntry): [string, string][] {
  const map = entry[isHttp(entry) ? "headers" : "env"];
  if (!isObject(map)) return [];
  return Object.entries(map).map(([key, value]) => [key, typeof value === "string" ? value : JSON.stringify(value)]);
}

/** Every secret the entry's env or header values name. */
export function entrySecrets(entry: McpEntry): string[] {
  return [...new Set(pairs(entry).flatMap(([, value]) => secretRefs(value)))];
}

function strings(value: JsonValue | undefined): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(strings);
  if (isObject(value)) return Object.values(value).flatMap(strings);
  return [];
}

/** Why the entry can't be added as written, or null. Mirrors the engine's checks. */
export function entryProblem(entry: McpEntry): string | null {
  if (entry.type === "sse") return "SSE servers aren’t supported; use streamable HTTP";
  if (entry.type !== undefined && entry.type !== "http" && entry.type !== "stdio") return `“${String(entry.type)}” isn’t stdio or http`;
  if (isHttp(entry)) {
    if (typeof entry.url !== "string" || !/^https?:\/\/\S+$/.test(entry.url)) return "It needs an http(s) URL";
    if (entry.command !== undefined) return "An HTTP server takes no command";
  } else {
    if (typeof entry.command !== "string" || entry.command.trim() === "") return "It needs a command";
    if (entry.url !== undefined) return "A command server takes no URL";
    if (entry.args !== undefined && !(Array.isArray(entry.args) && entry.args.every((a) => typeof a === "string"))) return "`args` must be strings";
  }
  const map = entry[isHttp(entry) ? "headers" : "env"];
  if (map !== undefined && !(isObject(map) && Object.values(map).every((v) => typeof v === "string"))) {
    return `\`${isHttp(entry) ? "headers" : "env"}\` must map names to strings`;
  }
  const outside = [entry.command, entry.args, entry.url].flatMap(strings).some((text) => secretRefs(text).length > 0);
  if (outside) return "Secrets can only go in env or header values";
  return null;
}

/** Why the server can't be added, or null: its name, its shape, and a value for every secret it names. */
export function addProblem(add: McpServerAdd): string | null {
  if (add.name === "") return "Name it";
  if (!SERVER_NAME.test(add.name)) return "Names use letters, digits, - and _ (up to 32)";
  if (!isObject(add.server)) return "It isn’t a server entry";
  const problem = entryProblem(add.server);
  if (problem) return problem;
  const missing = entrySecrets(add.server).find((name) => !add.secrets[name]);
  return missing ? `Enter ${missing}` : null;
}

/** Whether a literal value is probably a credential, so it's kept as a secret rather than written to a file. */
export function looksSecret(key: string, value: string): boolean {
  if (value === "" || value.includes("${")) return false;
  return /token|key|secret|password|passwd|auth|credential|cookie/i.test(key) || /^(Bearer|Basic) \S/.test(value);
}

/** What it does on the user's behalf: the command line it runs, or the host it connects to. */
export type Effect = { kind: "runs"; commandLine: string } | { kind: "connects"; host: string };

export function effectOf(entry: McpEntry): Effect {
  if (isHttp(entry)) {
    const url = typeof entry.url === "string" ? entry.url : "";
    let host = url;
    try {
      host = new URL(url).host;
    } catch {
      // Shown as written.
    }
    return { kind: "connects", host };
  }
  const args = Array.isArray(entry.args) ? entry.args.filter((a): a is string => typeof a === "string") : [];
  return { kind: "runs", commandLine: joinCommandLine([typeof entry.command === "string" ? entry.command : "", ...args]) };
}

/** "Runs `uvx mcp-server-fetch` on your computer" / "Connects to mcp.linear.app". */
export function describeEffect(effect: Effect): string {
  return effect.kind === "runs" ? `Runs \`${effect.commandLine}\` on your computer` : `Connects to ${effect.host}`;
}

/** Each env var or header as it will be sent; `secrets` names the saved secrets in its value. */
export interface SentValue {
  label: "Env" | "Header";
  key: string;
  value: string;
  secrets: string[];
}

export function sentValues(entry: McpEntry): SentValue[] {
  const label = isHttp(entry) ? "Header" : "Env";
  return pairs(entry).map(([key, value]) => ({ label, key, value, secrets: secretRefs(value) }));
}

/** Words quoted where needed, so the line reads as a shell would split it. */
export function joinCommandLine(words: string[]): string {
  return words
    .filter((w, i) => i > 0 || w !== "")
    .map((w) => (w === "" ? "''" : /^[\w@%+=:,./${}-]+$/.test(w) ? w : `'${w.replace(/'/g, `'\\''`)}'`))
    .join(" ");
}

/** A command line split the way a shell splits words (quotes and backslashes), or an error. */
export function splitCommandLine(line: string): string[] | { error: string } {
  const words: string[] = [];
  let word: string | null = null;
  let quote: "'" | '"' | null = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote === "'") {
      if (c === "'") quote = null;
      else word = (word ?? "") + c;
    } else if (quote === '"') {
      if (c === '"') quote = null;
      else if (c === "\\" && i + 1 < line.length && '"\\$`'.includes(line[i + 1])) word = (word ?? "") + line[++i];
      else word = (word ?? "") + c;
    } else if (/\s/.test(c)) {
      if (word !== null) words.push(word);
      word = null;
    } else if (c === "'" || c === '"') {
      quote = c;
      word ??= "";
    } else if (c === "\\" && i + 1 < line.length) {
      word = (word ?? "") + line[++i];
    } else {
      word = (word ?? "") + c;
    }
  }
  if (quote) return { error: "A quote isn’t closed" };
  if (word !== null) words.push(word);
  return words;
}
