// Code previews (docs/extensions-design.md §6): extension frames that render file types. Which one
// a file gets: the first `default` that matches replaces the built-in preview; the rest are listed
// beside Preview and Source.
import type { PreviewContribution } from "@/lib/protocol";

export type CodePreview = Extract<PreviewContribution, { form: "code" }>;

/** `extensions` entries match the end of the file name: `csv` matches `a.csv`, `stats.json` matches `run.stats.json`. */
export function matchesFile(preview: CodePreview, path: string): boolean {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  return preview.extensions.some((ext) => {
    const suffix = ext.toLowerCase().replace(/^\./, "");
    return name === suffix || name.endsWith(`.${suffix}`);
  });
}

/** The code previews for `path`, in the engine's order (which settles ties between defaults). */
export function codePreviewsFor(path: string, previews: readonly PreviewContribution[]): { main: CodePreview | null; options: CodePreview[] } {
  const matching = previews.filter((p): p is CodePreview => p.form === "code" && matchesFile(p, path));
  const main = matching.find((p) => p.priority === "default") ?? null;
  return { main, options: matching.filter((p) => p !== main) };
}

/** A stable key for one preview, as a view mode. */
export const previewMode = (preview: CodePreview): `ext:${string}` => `ext:${preview.extensionId}/${preview.id}`;
