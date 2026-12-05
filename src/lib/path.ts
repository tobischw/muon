/** The last segment of a path, for either separator: "src/a/b.ts" → "b.ts". The path itself when there's none. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}
