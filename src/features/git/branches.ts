// How the Git panel groups, filters and labels branches. Pure.
import { matchesQuery } from "@/components/search/search";
import type { GitBranch, GitBranchKind } from "@/lib/protocol";

/** Selects the branch rows, for moving between them with the arrow keys. */
export const BRANCH_ROW = "[data-branch-row]";

export interface BranchGroup {
  kind: GitBranchKind;
  title: string;
  branches: GitBranch[];
}

const GROUPS: readonly { kind: GitBranchKind; title: string }[] = [
  { kind: "thread", title: "Threads" },
  { kind: "local", title: "Local" },
  { kind: "remote", title: "Remote" },
];

/**
 * Branches in their groups (threads, local, remote), the default branch first and then the most
 * recently committed. `query` matches a branch's name, its last commit, or its thread's title
 * (`threadTitle`). Empty groups are left out.
 */
export function groupBranches(
  branches: readonly GitBranch[],
  defaultBranch: string | null,
  query = "",
  threadTitle: (threadId: string) => string | undefined = () => undefined,
): BranchGroup[] {
  const matches = (b: GitBranch) => matchesQuery([b.name, b.head.subject, b.threadId ? threadTitle(b.threadId) : ""].join(" "), query);
  const order = (a: GitBranch, b: GitBranch) =>
    Number(b.name === defaultBranch) - Number(a.name === defaultBranch) || b.head.at - a.head.at || a.name.localeCompare(b.name);
  return GROUPS.map(({ kind, title }) => ({
    kind,
    title,
    branches: branches.filter((b) => b.kind === kind && matches(b)).sort(order),
  })).filter((g) => g.branches.length > 0);
}

/** How a branch stands against the default branch: short text for the row and a sentence for its tooltip. */
export function aheadBehindLabel(branch: Pick<GitBranch, "ahead" | "behind">, defaultBranch: string | null): { text: string; title: string } | null {
  const { ahead, behind } = branch;
  if (ahead === undefined || behind === undefined || !defaultBranch) return null;
  if (ahead === 0 && behind === 0) return { text: "", title: `Even with ${defaultBranch}` };
  const text = [ahead > 0 ? `↑${ahead}` : "", behind > 0 ? `↓${behind}` : ""].filter(Boolean).join(" ");
  if (behind === 0) return { text, title: `${commits(ahead)} ahead of ${defaultBranch}` };
  if (ahead === 0) return { text, title: `${commits(behind)} behind ${defaultBranch}` };
  return { text, title: `${commits(ahead)} ahead of ${defaultBranch}, ${behind} behind` };
}

function commits(n: number): string {
  return `${n} ${n === 1 ? "commit" : "commits"}`;
}

/** The short form of a commit id, as git shows it. */
export function shortSha(sha: string): string {
  return sha.slice(0, 7);
}

/** The branches a comparison can be made against: every other branch, the default first. */
export function compareTargets(branches: readonly GitBranch[], current: string, defaultBranch: string | null): string[] {
  const names = branches.map((b) => b.name).filter((n) => n !== current);
  return [...names.filter((n) => n === defaultBranch), ...names.filter((n) => n !== defaultBranch)];
}
