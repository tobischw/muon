import { structuredPatch } from "diff";
import type { Patch } from "@/lib/protocol";

export type DiffRow = { kind: "add" | "del" | "ctx"; text: string } | { kind: "gap" };

const KINDS = { "+": "add", "-": "del", " ": "ctx" } as const;

/** The lines of a unified diff of `before` → `after`, with a gap row between hunks. */
export function patchRows({ path, before, after }: Patch, context = 3): DiffRow[] {
  const { hunks } = structuredPatch(path, path, before, after, undefined, undefined, { context });
  return hunks.flatMap((hunk, i) => {
    const rows: DiffRow[] = i > 0 ? [{ kind: "gap" }] : [];
    for (const line of hunk.lines) {
      const kind = KINDS[line[0] as keyof typeof KINDS];
      // Skips "\ No newline at end of file" markers.
      if (kind) rows.push({ kind, text: line.slice(1) });
    }
    return rows;
  });
}
