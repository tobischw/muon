// What a dropped, pasted or picked file becomes, and how many fit in one message. Pure.
import type { AttachmentKind } from "@/lib/protocol";

export const MAX_FILES = 20;
export const MAX_TOTAL_BYTES = 30 * 1024 * 1024;
/** Images are fitted so their long edge is at most this; it also keeps many-image requests valid. */
export const MAX_IMAGE_EDGE = 2000;
/** The Messages API takes images up to 5 MB of base64, which is 3.75 MB of file. */
export const MAX_MODEL_IMAGE_BYTES = ((5 * 1024 * 1024) / 4) * 3;
/** Formats the model reads as they are; anything else the browser decodes is re-encoded. */
export const MODEL_IMAGE_TYPES: ReadonlySet<string> = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);

const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "avif", "heic", "heif", "tif", "tiff"]);
const TEXT_EXTENSIONS = new Set(
  (
    "txt md markdown mdx log csv tsv json jsonc json5 yaml yml toml ini cfg conf env xml html htm css scss sass less " +
    "svg js jsx mjs cjs ts tsx mts cts vue svelte astro rs go py rb php java kt kts swift c h cc cpp hpp cs m mm " +
    "sh bash zsh fish ps1 sql graphql gql proto lua r dart ex exs erl hs scala clj elm zig nim tf hcl " +
    "dockerfile makefile gitignore lock patch diff"
  ).split(" "),
);

function extension(name: string): string {
  const base = name.toLowerCase().split("/").pop() ?? "";
  const dot = base.lastIndexOf(".");
  return dot === -1 ? base : base.slice(dot + 1);
}

/**
 * The kind of a file, from its name and declared type. The engine decides for sure from the
 * bytes; this picks the chip to show and whether to decode it as an image.
 */
export function classifyFile(name: string, type: string): AttachmentKind {
  const ext = extension(name);
  // SVG is markup: the model reads it as text.
  if (type === "image/svg+xml" || ext === "svg") return "text";
  if (type.startsWith("image/") || IMAGE_EXTENSIONS.has(ext)) return "image";
  if (type === "application/pdf" || ext === "pdf") return "pdf";
  if (type.startsWith("text/") || /^application\/(json|xml|javascript|x-sh|toml|yaml)/.test(type) || TEXT_EXTENSIONS.has(ext)) {
    return "text";
  }
  return "file";
}

export type LimitProblem = "count" | "size";

/**
 * Which of `incoming` fit beside `current`, in order, within the file count and total size.
 * `problem` says why the rest were left out.
 */
export function fitWithinLimits<T extends { size: number }>(
  current: readonly { size: number }[],
  incoming: readonly T[],
): { accepted: T[]; problem: LimitProblem | null } {
  let count = current.length;
  let total = current.reduce((sum, f) => sum + f.size, 0);
  const accepted: T[] = [];
  let problem: LimitProblem | null = null;
  for (const file of incoming) {
    if (count >= MAX_FILES) {
      problem ??= "count";
      continue;
    }
    if (total + file.size > MAX_TOTAL_BYTES) {
      problem ??= "size";
      continue;
    }
    accepted.push(file);
    count += 1;
    total += file.size;
  }
  return { accepted, problem };
}

export const LIMIT_MESSAGE: Record<LimitProblem, string> = {
  count: `Up to ${MAX_FILES} files per message.`,
  size: `Up to ${MAX_TOTAL_BYTES / 1024 / 1024} MB of files per message.`,
};

/** The size an image is drawn at for the model: its own, or scaled so the long edge fits. */
export function fitImage(width: number, height: number, maxEdge = MAX_IMAGE_EDGE): { width: number; height: number } {
  const scale = Math.min(1, maxEdge / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** Inserts a path reference at the cursor, spaced from the words around it. */
export function insertReference(text: string, cursor: number, path: string): { text: string; cursor: number } {
  const before = text.slice(0, cursor);
  const after = text.slice(cursor);
  const lead = before && !/\s$/.test(before) ? " " : "";
  const trail = after && /^\s/.test(after) ? "" : " ";
  const inserted = `${lead}${path}${trail}`;
  return { text: before + inserted + after, cursor: cursor + inserted.length };
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
