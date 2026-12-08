// "Merge into main?": the confirmation an extension opens with `muon.mergeThread`. Nothing merges
// until the user clicks Merge in it, and then only once the thread's agent has the branch ready.
import { create } from "zustand";
import type { AgentId } from "@/lib/protocol";

interface MergeRequest {
  threadId: AgentId;
  /** True once merged, false when it couldn't be, null when the user cancels. */
  resolve: (merged: boolean | null) => void;
}

export const useMergeDialog = create<{ request: MergeRequest | null }>(() => ({ request: null }));

/** Asks the user to merge the thread; resolves with what happened. A newer ask cancels an open one. */
export function askMergeThread(threadId: AgentId): Promise<boolean | null> {
  useMergeDialog.getState().request?.resolve(null);
  return new Promise((resolve) => useMergeDialog.setState({ request: { threadId, resolve } }));
}

export function closeMergeDialog(merged: boolean | null): void {
  takeMergeDialog()?.resolve(merged);
}

/** Closes the dialog, leaving its answer to the caller: a merge ends after its agent's turn. */
export function takeMergeDialog(): MergeRequest | null {
  const request = useMergeDialog.getState().request;
  useMergeDialog.setState({ request: null });
  return request;
}
