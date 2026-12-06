// Paths a markdown file names (image sources, links), resolved against the file's own folder.
import { ARTIFACT_PREFIX, isArtifactPath } from "@/lib/protocol";

/** `https:`, `mailto:`, `data:`, `//host/…`: anything that isn't a path in the file's tree. */
export function isExternalRef(ref: string): boolean {
  return /^[a-z][a-z\d+.-]*:/i.test(ref) || ref.startsWith("//");
}

/**
 * The path `ref` names from the markdown file at `fromFile`, from the same root (the worktree, or
 * the session's artifacts). A leading `/` means the root, as on GitHub. Null for external URLs,
 * in-page anchors, and paths that climb out of the root.
 */
export function resolveRelative(fromFile: string, ref: string): string | null {
  if (isExternalRef(ref) || ref.startsWith("#")) return null;
  let path = ref.replace(/[?#].*$/, "");
  try {
    path = decodeURI(path);
  } catch {
    // A stray `%`: use the path as written.
  }
  const prefix = isArtifactPath(fromFile) ? ARTIFACT_PREFIX : "";
  const segments = path.startsWith("/") ? [] : fromFile.slice(prefix.length).split("/").slice(0, -1);
  for (const segment of path.split("/")) {
    if (segment === "" || segment === ".") continue;
    if (segment !== "..") segments.push(segment);
    else if (segments.pop() === undefined) return null;
  }
  return segments.length > 0 ? prefix + segments.join("/") : null;
}
