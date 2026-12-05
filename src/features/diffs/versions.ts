// Turning transcript steps into the two sides of a diff editor. Pure.
import type { FileVersions, Patch } from "@/lib/protocol";

/**
 * Before and after one edit. When the edit's new text appears exactly once in the file as it is
 * now, both sides are the whole file (with the old text put back on the left), so the edit shows
 * in context and later edits elsewhere cancel out. Otherwise just the edited text, both ways.
 */
export function patchVersions({ path, before, after }: Patch, current: string | null): FileVersions {
  if (current !== null && after !== "") {
    const at = current.indexOf(after);
    if (at !== -1 && current.indexOf(after, at + 1) === -1) {
      return { path, original: current.slice(0, at) + before + current.slice(at + after.length), modified: current };
    }
  }
  return { path, original: before, modified: after };
}

const FENCE = /^(`{3,}|~{3,})[ \t]*(?:diff|patch)[ \t]*\n([\s\S]*?)^\1[ \t]*$/gm;

/** The bodies of the fenced `diff` (or `patch`) blocks in markdown, in order. */
export function fencedDiffs(markdown: string): string[] {
  return [...markdown.matchAll(FENCE)].map((match) => match[2]);
}

/** Separates hunks on both sides, where the unchanged lines between them were left out. */
const HUNK_GAP = "⋯";

/**
 * Both sides of a unified diff: context lines on both, `-` lines on the left, `+` on the right.
 * The path comes from its `+++` header (or `---` for a deletion), else `fallbackPath`; with
 * several files, the first one's path is used and their hunks follow one another.
 */
export function unifiedDiffVersions(diff: string, fallbackPath = "diff"): FileVersions {
  const original: string[] = [];
  const modified: string[] = [];
  let path: string | null = null;
  let hunks = 0;
  const lines = diff.replace(/\n$/, "").split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("--- ") && lines[i + 1]?.startsWith("+++ ")) {
      path ??= headerPath(lines[i + 1].slice(4)) ?? headerPath(line.slice(4));
      i++;
      continue;
    }
    if (line.startsWith("@@")) {
      if (hunks++ > 0) {
        original.push(HUNK_GAP);
        modified.push(HUNK_GAP);
      }
      continue;
    }
    if (/^(diff --git|index |new file mode|deleted file mode|similarity index|rename (from|to) )/.test(line)) continue;
    if (line.startsWith("\\")) continue; // "\ No newline at end of file"
    const sign = line[0];
    const text = line.slice(1);
    if (sign === "-") original.push(text);
    else if (sign === "+") modified.push(text);
    else {
      // Context, or a blank line whose leading space was trimmed away.
      const shared = sign === " " ? text : line;
      original.push(shared);
      modified.push(shared);
    }
  }
  return { path: path ?? fallbackPath, original: joinLines(original), modified: joinLines(modified) };
}

/** `a/src/x.ts` → `src/x.ts`; `/dev/null` → null. Drops a trailing timestamp. */
function headerPath(raw: string): string | null {
  const path = raw.split("\t")[0].trim();
  if (!path || path === "/dev/null") return null;
  return path.replace(/^[ab]\//, "");
}

function joinLines(lines: string[]): string {
  return lines.length ? `${lines.join("\n")}\n` : "";
}
