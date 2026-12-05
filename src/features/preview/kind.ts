// What a file is, judged by its path, and so how it previews. Pure.
import type { BuiltinPreview } from "@/lib/protocol";

export type PreviewKind = "markdown" | "html" | "svg" | "mermaid" | "image" | "code" | "binary";

const KIND_BY_EXTENSION: Record<string, PreviewKind> = {
  md: "markdown",
  markdown: "markdown",
  mdx: "markdown",
  html: "html",
  htm: "html",
  svg: "svg",
  mmd: "mermaid",
  mermaid: "mermaid",
  png: "image",
  jpg: "image",
  jpeg: "image",
  gif: "image",
  webp: "image",
  avif: "image",
  bmp: "image",
  ico: "image",
};

/** Files with no useful text form. Anything unlisted is tried as text. */
const BINARY_EXTENSIONS = new Set([
  "pdf",
  "zip",
  "gz",
  "tgz",
  "bz2",
  "xz",
  "7z",
  "rar",
  "tar",
  "jar",
  "war",
  "class",
  "wasm",
  "exe",
  "dll",
  "so",
  "dylib",
  "o",
  "a",
  "lib",
  "bin",
  "dat",
  "db",
  "sqlite",
  "sqlite3",
  "woff",
  "woff2",
  "ttf",
  "otf",
  "eot",
  "mp3",
  "wav",
  "ogg",
  "flac",
  "m4a",
  "mp4",
  "mov",
  "webm",
  "mkv",
  "avi",
  "psd",
  "sketch",
  "fig",
  "heic",
  "tiff",
  "tif",
  "dmg",
  "iso",
  "pyc",
]);

function extensionOf(path: string): string {
  return path.match(/\.([^./]+)$/)?.[1]?.toLowerCase() ?? "";
}

/** An extension's mapping of more file types onto a built-in renderer (`previews`, mapping form). */
export interface PreviewMapping {
  /** Matched against the end of the file name, so "stats.json" works as well as "mdc". */
  extensions: readonly string[];
  as: BuiltinPreview;
}

/**
 * Built-in kinds win, so a mapping can only add file types, never take one over; among mappings
 * the first that matches wins. Everything else is tried as text.
 */
export function previewKind(path: string, mappings: readonly PreviewMapping[] = []): PreviewKind {
  const extension = extensionOf(path);
  if (BINARY_EXTENSIONS.has(extension)) return "binary";
  return KIND_BY_EXTENSION[extension] ?? mappedKind(path, mappings) ?? "code";
}

function mappedKind(path: string, mappings: readonly PreviewMapping[]): PreviewKind | undefined {
  const name = (path.split("/").at(-1) ?? path).toLowerCase();
  const matches = (ending: string) => {
    const wanted = ending.toLowerCase();
    return name === wanted || name.endsWith(`.${wanted}`);
  };
  return mappings.find((m) => m.extensions.some(matches))?.as;
}

/** Kinds that render as something other than their text, so they offer a Source view. */
export function hasSourceView(kind: PreviewKind): boolean {
  return kind === "markdown" || kind === "html" || kind === "svg" || kind === "mermaid";
}

/** Kinds whose content is text (and so can be copied). */
export function isTextKind(kind: PreviewKind): boolean {
  return kind !== "image" && kind !== "binary";
}
