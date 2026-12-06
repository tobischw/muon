// The Git dialogs, mounted once for the whole app (GitDialogs), asked for from anywhere.
import { create } from "zustand";
import type { AgentId, ProjectId } from "@/lib/protocol";

/** A branch made from a thread: where it went. */
export interface CreatedBranch {
  name: string;
  /** The remote it was pushed to; null when it was only made here. */
  remote: string | null;
  local: boolean;
}

interface CreateBranchRequest {
  threadId: AgentId;
  /** Prefilled instead of a name from the thread's title. */
  name?: string;
  resolve: (created: CreatedBranch | null) => void;
}

interface NewThreadRequest {
  projectId: ProjectId;
  /** The branch (or commit) its worktree starts at. */
  base: string;
}

interface GitDialogsStore {
  createBranch: CreateBranchRequest | null;
  newThread: NewThreadRequest | null;
}

export const useGitDialogs = create<GitDialogsStore>(() => ({ createBranch: null, newThread: null }));

/** Asks the user to name and make a branch from the thread; resolves to it, or null if they didn't. */
export function askCreateBranch(threadId: AgentId, name?: string): Promise<CreatedBranch | null> {
  useGitDialogs.getState().createBranch?.resolve(null);
  return new Promise((resolve) => useGitDialogs.setState({ createBranch: { threadId, name, resolve } }));
}

export function closeCreateBranch(created: CreatedBranch | null): void {
  const request = useGitDialogs.getState().createBranch;
  useGitDialogs.setState({ createBranch: null });
  request?.resolve(created);
}

/** Asks for the first message of a thread that starts at `base`. */
export function askNewThreadFrom(projectId: ProjectId, base: string): void {
  useGitDialogs.setState({ newThread: { projectId, base } });
}

export function closeNewThread(): void {
  useGitDialogs.setState({ newThread: null });
}
