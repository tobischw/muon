// Finding references to files in free text: `src/app.tsx`, `./README.md`, `src/app.tsx:42`.
// Only tokens that name a file the worktree actually has become references, plus session
// artifacts (`artifact:plan.md`), whose prefix makes them unambiguous.
import { ARTIFACT_PREFIX, isArtifactPath } from "@/lib/protocol";

export interface FileRef {
  /** Worktree-relative path without a leading `./`, or an `artifact:` path. */
  path: string;
  line?: number;
}

export type TextSegment = { text: string; ref?: FileRef };

/** For callers whose worktree file list isn't loaded: only artifact paths resolve. */
export const NO_FILES: ReadonlySet<string> = new Set();

/**
 * A path-ish token ending in a word character (optionally prefixed `artifact:` or `./`),
 * then an optional `:line` or `:line:col`.
 */
const CANDIDATE = new RegExp(`(?:${ARTIFACT_PREFIX}|\\./)?[\\w@+\\-./]*\\w(?::(\\d+)(?::\\d+)?)?`, "g");
const LINE_SUFFIX = /(?::\d+){1,2}$/;
const IMAGE = /\.(png|jpe?g|gif|webp|avif|bmp|ico|svg)$/i;

export function isImagePath(path: string): boolean {
  return IMAGE.test(path);
}

/** The reference `token` makes, if it is exactly one known file (with an optional line). */
export function resolveFileRef(token: string, files: ReadonlySet<string>): FileRef | null {
  const trimmed = token.trim();
  const [segment] = splitFileRefs(trimmed, files);
  return segment?.ref && segment.text === trimmed ? segment.ref : null;
}

/** Splits `text` into plain runs and file references, keeping every character. */
export function splitFileRefs(text: string, files: ReadonlySet<string>): TextSegment[] {
  const segments: TextSegment[] = [];
  let plainStart = 0;
  for (const match of text.matchAll(CANDIDATE)) {
    const ref = toRef(match, files);
    if (!ref) continue;
    if (match.index > plainStart) segments.push({ text: text.slice(plainStart, match.index) });
    segments.push({ text: match[0], ref });
    plainStart = match.index + match[0].length;
  }
  if (plainStart < text.length) segments.push({ text: text.slice(plainStart) });
  return segments;
}

function toRef(match: RegExpExecArray, files: ReadonlySet<string>): FileRef | null {
  const [token, line] = match;
  const path = (line ? token.replace(LINE_SUFFIX, "") : token).replace(/^\.\//, "");
  if (!isArtifactPath(path)) {
    // A bare word like `LICENSE` is too likely to be prose; insist on a directory or an extension.
    if (!/[/.]/.test(path) || !files.has(path)) return null;
  }
  return line ? { path, line: Number(line) } : { path };
}
