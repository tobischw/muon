// File reads for the stylesheet tests. Node's types aren't part of the app's TypeScript
// program (adding them would leak into UI code), so node:fs is loaded by name and typed here.
interface Fs {
  readFileSync(path: URL, encoding: "utf8"): string;
}

const fs = (await import("node:fs" as string)) as Fs;

/** A file's text, from a path relative to `base` (a test's import.meta.url). */
export function readText(path: string, base: string): string {
  return fs.readFileSync(new URL(path, base), "utf8");
}
