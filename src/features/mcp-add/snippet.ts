// Pasted Claude Code snippets: a whole `{"mcpServers": {...}}`, a `{"name": {entry}}` map, a bare
// entry, or a `"name": {entry}` line copied out of a file.
import type { JsonValue, McpScope, McpServerAdd } from "@/lib/protocol";
import { addFromForm, formFromEntry, type McpServerForm } from "./form";
import { addProblem, entryProblem, isObject, type McpEntry } from "./server";

/** One server from a snippet; `name` is null for a bare entry, which the form names. */
export interface SnippetEntry {
  name: string | null;
  entry: McpEntry;
}

const ENTRY_KEYS = ["command", "url", "type", "args", "env", "headers"];

function looksLikeEntry(value: McpEntry): boolean {
  return ENTRY_KEYS.some((key) => key in value);
}

/** JSON as people paste it: maybe with trailing commas, maybe without the outer braces. */
function parseLoose(text: string): JsonValue | undefined {
  const cleaned = text.trim().replace(/,(\s*[}\]])/g, "$1").replace(/,\s*$/, "");
  for (const candidate of [cleaned, `{${cleaned}}`]) {
    try {
      return JSON.parse(candidate) as JsonValue;
    } catch {
      // Try the next reading.
    }
  }
  return undefined;
}

export function parseSnippet(text: string): { entries: SnippetEntry[] } | { error: string } {
  if (text.trim() === "") return { entries: [] };
  const value = parseLoose(text);
  if (!isObject(value)) return { error: "That isn’t a JSON object" };
  const servers = isObject(value.mcpServers) ? value.mcpServers : value;
  if (servers === value && looksLikeEntry(value)) return { entries: [{ name: null, entry: value }] };
  const entries: SnippetEntry[] = [];
  for (const [name, entry] of Object.entries(servers)) {
    if (!isObject(entry)) return { error: `“${name}” isn’t a server entry` };
    entries.push({ name, entry });
  }
  return entries.length > 0 ? { entries } : { error: "It has no servers" };
}

/** A server offered in a list (a snippet with several, or Claude Code's): ready to add, or why not. */
export interface Candidate {
  name: string;
  add: McpServerAdd | null;
  problem: string | null;
}

/** Credential-looking literals become secrets on the way, so they never reach a file. */
export function toCandidate(name: string, entry: McpEntry, scope: McpScope): Candidate {
  const invalid = entryProblem(entry);
  if (invalid) return { name, add: null, problem: invalid };
  const result = addFromForm(formFromEntry(name, entry, scope, true));
  if ("error" in result) return { name, add: null, problem: result.error };
  const problem = addProblem(result.add);
  return { name, add: problem ? null : result.add, problem };
}

/** What pasting `text` does to the form: fills it with one server, offers several, or says why it can't. */
export function applySnippet(
  form: McpServerForm,
  text: string,
): { form: McpServerForm } | { entries: { name: string; entry: McpEntry }[] } | { error: string } | null {
  const parsed = parseSnippet(text);
  if ("error" in parsed) return parsed;
  const [first, ...rest] = parsed.entries;
  if (!first) return null;
  if (rest.length > 0) return { entries: parsed.entries.map((e) => ({ name: e.name ?? "", entry: e.entry })) };
  const problem = entryProblem(first.entry);
  if (problem) return { error: problem };
  return { form: formFromEntry(first.name ?? form.name, first.entry, form.scope, true) };
}

/** `picked` with `name` added or removed. */
export function togglePicked(picked: ReadonlySet<string>, name: string): Set<string> {
  const next = new Set(picked);
  if (!next.delete(name)) next.add(name);
  return next;
}
