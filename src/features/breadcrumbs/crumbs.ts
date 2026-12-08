// The segments of a file's path, and what each segment's menu lists.

export interface Crumb {
  name: string;
  /** The path up to and including this segment, e.g. "src/lib" for "lib" in "src/lib/api.ts". */
  path: string;
  /** The folder that holds this segment: "" for the worktree root. */
  parent: string;
}

export interface FolderEntry {
  name: string;
  path: string;
  folder: boolean;
}

/** One crumb per segment of `path`, from the root folder down to the file. */
export function crumbs(path: string): Crumb[] {
  const parts = path.split("/").filter(Boolean);
  return parts.map((name, i) => ({
    name,
    path: parts.slice(0, i + 1).join("/"),
    parent: parts.slice(0, i).join("/"),
  }));
}

/** What `folder` holds directly, from a flat list of file paths: folders first, then files, each by name. */
export function folderEntries(files: readonly string[], folder: string): FolderEntry[] {
  const prefix = folder ? `${folder}/` : "";
  const entries = new Map<string, FolderEntry>();
  for (const file of files) {
    if (!file.startsWith(prefix)) continue;
    const rest = file.slice(prefix.length);
    const slash = rest.indexOf("/");
    const name = slash === -1 ? rest : rest.slice(0, slash);
    if (!name || entries.has(name)) continue;
    entries.set(name, { name, path: prefix + name, folder: slash !== -1 });
  }
  return [...entries.values()].sort((a, b) => Number(b.folder) - Number(a.folder) || a.name.localeCompare(b.name));
}
