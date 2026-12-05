// Claude Code's user-scope servers (`mcpServers` in `~/.claude.json`), offered for import into every
// project. The file is only ever read.
import type { JsonValue } from "@/lib/protocol";
import { isObject } from "./server";
import { toCandidate, type Candidate } from "./snippet";

/** Every server listed, sorted by name; those that can't be imported say why. */
export function claudeCodeCandidates(mcpServers: JsonValue | null): Candidate[] {
  if (!isObject(mcpServers)) return [];
  return Object.entries(mcpServers)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, entry]) =>
      isObject(entry) ? toCandidate(name, entry, "allProjects") : { name, add: null, problem: "It isn’t a server entry" },
    );
}
