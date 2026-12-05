// Turns a flat file list into the rows of a collapsible tree.

export interface TreeNode {
  name: string;
  path: string;
  /** Present for folders. */
  children?: TreeNode[];
}

export interface TreeRow {
  node: TreeNode;
  depth: number;
}

/** Nested folders and files; folders first, each level sorted by name. */
export function buildTree(paths: readonly string[]): TreeNode[] {
  const root: TreeNode = { name: "", path: "", children: [] };
  for (const path of paths) {
    let parent = root;
    const parts = path.split("/");
    parts.forEach((name, i) => {
      const isFile = i === parts.length - 1;
      const nodePath = parts.slice(0, i + 1).join("/");
      let node = parent.children!.find((c) => c.name === name && !c.children === isFile);
      if (!node) {
        node = isFile ? { name, path: nodePath } : { name, path: nodePath, children: [] };
        parent.children!.push(node);
      }
      parent = node;
    });
  }
  sortTree(root);
  return root.children!;
}

function sortTree(node: TreeNode) {
  node.children?.sort((a, b) => Number(!a.children) - Number(!b.children) || a.name.localeCompare(b.name));
  node.children?.forEach(sortTree);
}

/** The rows currently visible given which folders are expanded. */
export function visibleRows(nodes: readonly TreeNode[], expanded: ReadonlySet<string>, depth = 0): TreeRow[] {
  return nodes.flatMap((node) => [
    { node, depth },
    ...(node.children && expanded.has(node.path) ? visibleRows(node.children, expanded, depth + 1) : []),
  ]);
}

/** Every folder above `path`, e.g. "a/b/c.ts" → ["a", "a/b"]. */
export function ancestors(path: string): string[] {
  const parts = path.split("/");
  return parts.slice(0, -1).map((_, i) => parts.slice(0, i + 1).join("/"));
}

/** Paths whose name contains the query (case-insensitive), with their folders kept. */
export function filterPaths(paths: readonly string[], query: string): string[] {
  const q = query.trim().toLowerCase();
  return q ? paths.filter((p) => p.toLowerCase().includes(q)) : [...paths];
}
