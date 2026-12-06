// The wire types between the engine and the UI. They're generated from
// crates/muon-protocol/src/protocol.rs into protocol.generated.ts (`pnpm gen:protocol`); import them
// from here. This module adds what ts-rs can't carry over: Rust's id aliases and constants.

import type { AgentStatus } from "./protocol.generated";

export type * from "./protocol.generated";

// Rust's type aliases, which ts-rs resolves to their targets. They name what a string or number holds.
export type AgentId = string;
export type ProjectId = string;
/** `"local"` for this computer, or an id from `runners.list`. */
export type RunnerId = string;
export type ProcessId = string;
/** A person in a shared project: `m_` and 16 base32 characters. */
export type MemberId = string;
/** One of a person's devices: `d_` and 26 base32 characters. */
export type DeviceId = string;
/** `i_` and 16 base32 characters. */
export type InviteId = string;
/** Small numbers, unique within one agent's list. */
export type TaskId = number;

/**
 * Paths starting with this prefix are session artifacts: files kept with the
 * thread (outside the worktree), never committed. Show them as ephemeral.
 */
export const ARTIFACT_PREFIX = "artifact:";

export function isArtifactPath(path: string): boolean {
  return path.startsWith(ARTIFACT_PREFIX);
}

export const LOCAL_RUNNER: RunnerId = "local";

/** The statuses `AgentStatus::is_active` counts as running. */
export const ACTIVE_STATUSES: ReadonlySet<AgentStatus> = new Set(["thinking", "working", "waiting"]);
