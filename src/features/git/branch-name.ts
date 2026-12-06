// Names for branches made from a thread: a suggestion from its title, and what git won't take. Pure.

/** Where a shared thread's branch goes by default. */
export const BRANCH_PREFIX = "feature/";
/** Long enough to say what it is; git and hosting sites show more, but people type these. */
const MAX_SLUG = 48;

/** "Fix the login redirect!" → "fix-the-login-redirect": lowercase ASCII words joined by hyphens. */
export function slugify(title: string): string {
  const words = title
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  if (words.length <= MAX_SLUG) return words;
  const cut = words.slice(0, MAX_SLUG + 1);
  const end = cut.lastIndexOf("-");
  return (end > 0 ? cut.slice(0, end) : cut.slice(0, MAX_SLUG)).replace(/-+$/, "");
}

/**
 * A branch name for a thread's work, `feature/<its title>`, made unique against `taken` (branch
 * names, local or on a remote without the remote's prefix) by adding `-2`, `-3`, ….
 */
export function suggestBranchName(title: string, taken: Iterable<string> = []): string {
  const base = `${BRANCH_PREFIX}${slugify(title) || "thread"}`;
  const used = new Set(taken);
  if (!used.has(base)) return base;
  let n = 2;
  while (used.has(`${base}-${n}`)) n++;
  return `${base}-${n}`;
}

/** Branch names a remote already has, without the remote: `origin/feature/x` → `feature/x`. */
export function takenNames(branchNames: Iterable<string>): string[] {
  return [...branchNames].map((name) => name.replace(/^origin\//, ""));
}

/** Why git wouldn't take `name` as a new branch here, in a sentence; null when it would. */
export function branchNameProblem(raw: string): string | null {
  const name = raw.trim();
  if (!name) return "Name the branch.";
  if (name.startsWith("muon/")) return "Branches under muon/ are Muon's own.";
  if (name === "HEAD" || name.startsWith("-") || name.startsWith("/") || name.endsWith("/") || name.endsWith(".")) {
    return `${name} can't be a branch name.`;
  }
  // git check-ref-format's rules, the ones people run into.
  if (/\s/.test(name)) return "Branch names can't have spaces.";
  if (/[~^:?*[\\\x00-\x1f\x7f]/.test(name) || name.includes("..") || name.includes("@{") || name.includes("//")) {
    return `${name} can't be a branch name.`;
  }
  if (name.split("/").some((part) => part.startsWith(".") || part.endsWith(".lock"))) return `${name} can't be a branch name.`;
  return null;
}
