// "Allow all files": an agent may read any file in the project without asking. Pure.
import type { ExternalFilePolicy, FileAccess } from "@/lib/protocol";

/** The glob that matches every file. Secrets still need their own OK; the engine enforces that. */
export const ALL_FILES = "**";

/** Whether this policy already lets the agent read everything. */
export function allowsAllFiles(policy: ExternalFilePolicy): boolean {
  return policy.access === "allowReads" && policy.userGlobs.includes(ALL_FILES);
}

/** The policy change that allows everything, keeping the user's other globs. */
export function withAllFiles(policy: ExternalFilePolicy): [FileAccess | null, string[]] {
  return ["allowReads", policy.userGlobs.includes(ALL_FILES) ? policy.userGlobs : [...policy.userGlobs, ALL_FILES]];
}
