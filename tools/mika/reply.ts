// The seam between the A2A server and whatever writes Mika's replies: Claude in production,
// a scripted fake in tests.
import type { FileRequest, Incoming } from "./a2a.ts";

/** One earlier exchange in a conversation (`contextId`). */
export interface Turn {
  role: "user" | "assistant";
  text: string;
}

export interface ReplyRequest {
  /** Carries the files Muon sent, on a first message or on a continuation. */
  incoming: Incoming;
  /** Earlier turns with this context, oldest first, alternating user and assistant. */
  history: Turn[];
  /** The client understands file requests and this reply hasn't used up its rounds. */
  canRequestFiles: boolean;
  /** What the replier returned with its last file request in this task; null on a fresh task. */
  resume: unknown;
  signal: AbortSignal;
  /** Called with each piece of reply text, in order. */
  onText: (text: string) => void;
}

/** Ends the task input-required until Muon answers; `resume` comes back with that answer. */
export interface PendingFileRequest extends FileRequest {
  resume: unknown;
}

/**
 * Writes one reply, streaming it through `onText`. Resolves with a file request to pause for
 * files (only when `canRequestFiles`), or nothing when the reply is done. Throws `ReplyError` for
 * failures worth showing as they are.
 */
export type Replier = (request: ReplyRequest) => Promise<PendingFileRequest | void>;

/** A failure whose message is safe and useful to show the user verbatim. */
export class ReplyError extends Error {}
