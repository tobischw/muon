// The add-server form: a name, a command line or URL, env vars or headers that may be secret, and
// a scope, turned into what the engine adds. Secret values never go into the definition: a row
// marked secret becomes `${secret:KEY}`, its value goes to `secrets`.
import type { McpScope, McpServerAdd } from "@/lib/protocol";
import {
  addProblem,
  isHttp,
  isObject,
  joinCommandLine,
  looksSecret,
  pairs,
  secretNameFor,
  secretRef,
  secretRefs,
  splitCommandLine,
  type McpEntry,
} from "./server";

export type Transport = "stdio" | "http";

/** An env var (command servers) or header (HTTP servers). A secret row's value is the secret itself. */
export interface FormRow {
  key: string;
  value: string;
  secret: boolean;
}

export interface McpServerForm {
  name: string;
  transport: Transport;
  commandLine: string;
  url: string;
  rows: FormRow[];
  scope: McpScope;
  /** Values for secrets that plain rows name as `${secret:NAME}` (an agent's proposal does this). */
  secretValues: Record<string, string>;
}

export const SCOPE_OPTIONS: { value: McpScope; label: string }[] = [
  { value: "project", label: "This project" },
  { value: "allProjects", label: "All projects" },
];

export function emptyForm(scope: McpScope = "project"): McpServerForm {
  return { name: "", transport: "stdio", commandLine: "", url: "", rows: [], scope, secretValues: {} };
}

/**
 * A form filled from an entry. A value that is exactly `${secret:KEY}` for its own key becomes a secret
 * row to fill in; with `markSecrets`, literal values that look like credentials become secret rows too,
 * so pasted tokens end up in `config.json` rather than a file. `known` holds secret values typed already.
 */
export function formFromEntry(
  name: string,
  entry: McpEntry,
  scope: McpScope,
  markSecrets: boolean,
  known: Record<string, string> = {},
): McpServerForm {
  const transport: Transport = isHttp(entry) ? "http" : "stdio";
  const args = Array.isArray(entry.args) ? entry.args.filter((a): a is string => typeof a === "string") : [];
  const command = typeof entry.command === "string" ? entry.command : "";
  const rows = pairs(entry).map(([key, value]): FormRow => {
    if (value === secretRef(secretNameFor(key))) return { key, value: known[secretNameFor(key)] ?? "", secret: true };
    return { key, value, secret: markSecrets && looksSecret(key, value) };
  });
  return {
    name,
    transport,
    commandLine: command ? joinCommandLine([command, ...args]) : "",
    url: typeof entry.url === "string" ? entry.url : "",
    rows,
    scope,
    secretValues: known,
  };
}

/** The secrets plain rows name, which need a value typed in. */
export function namedSecrets(form: McpServerForm): string[] {
  return [...new Set(form.rows.filter((r) => !r.secret).flatMap((r) => secretRefs(r.value)))];
}

/** What the engine adds, or why the form can't be turned into it yet. */
export function addFromForm(form: McpServerForm): { add: McpServerAdd } | { error: string } {
  const secrets: Record<string, string> = {};
  const values: Record<string, string> = {};
  for (const row of form.rows) {
    const key = row.key.trim();
    if (key === "") {
      if (row.value === "") continue;
      return { error: `Name the ${form.transport === "http" ? "header" : "variable"}` };
    }
    if (key in values) return { error: `${key} is listed twice` };
    if (row.secret) {
      const name = secretNameFor(key);
      values[key] = secretRef(name);
      secrets[name] = row.value;
    } else {
      values[key] = row.value;
    }
  }
  for (const name of namedSecrets(form)) secrets[name] ??= form.secretValues[name] ?? "";
  const server: McpEntry = {};
  if (form.transport === "http") {
    server.type = "http";
    server.url = form.url.trim();
    if (Object.keys(values).length > 0) server.headers = values;
  } else {
    const words = splitCommandLine(form.commandLine.trim());
    if (!Array.isArray(words)) return words;
    const [command = "", ...args] = words;
    server.command = command;
    if (args.length > 0) server.args = args;
    if (Object.keys(values).length > 0) server.env = values;
  }
  return { add: { name: form.name.trim(), server, scope: form.scope, secrets } };
}

/** Why Save is off, or null. */
export function formProblem(form: McpServerForm): string | null {
  if (form.transport === "stdio" && form.commandLine.trim() === "") return "Enter the command";
  if (form.transport === "http" && form.url.trim() === "") return "Enter the URL";
  const result = addFromForm(form);
  if ("error" in result) return result.error;
  return addProblem(result.add);
}

/** The definition the form describes, for the summary line; null while it doesn't parse. */
export function entryOfForm(form: McpServerForm): McpEntry | null {
  const result = addFromForm(form);
  return "add" in result && isObject(result.add.server) ? result.add.server : null;
}
