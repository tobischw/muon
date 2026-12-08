// Screenshot steps: the `screenshot` tool's calls, and the images they saved. Pure.
import type { AgentId, ToolCall, ToolResult } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import { artifactLabel } from "@/features/artifacts/kind";

export function isScreenshotCall(call: ToolCall): boolean {
  return call.name === "screenshot";
}

/** Whether a screenshot step shows as a visual card: while running, or once it saved an image. */
export function showsAsCard(call: ToolCall, result: ToolResult | null): boolean {
  return isScreenshotCall(call) && (result === null || (result.ok && result.images.length > 0));
}

/** One image a screenshot step saved. */
export interface Screenshot {
  agentId: AgentId;
  /** The transcript item's key (an event seq), so screenshots order across agents. */
  key: string;
  callId: string;
  path: string;
  /** What was captured: a URL, a worktree file or an artifact. */
  target: string;
  /** The result's summary, e.g. "1280×800". */
  size: string;
  /** When the step finished. */
  at: number;
}

/** What a screenshot step points at: its detail, else its title without the verb. */
export function screenshotTarget(call: ToolCall): string {
  return call.detail?.trim() || call.title.replace(/^screenshot\s+/i, "");
}

/** Transcripts only grow by replacement, so each array's screenshots are worked out once. */
const byTranscript = new WeakMap<readonly TranscriptItem[], Screenshot[]>();

/** The images an agent's screenshot steps saved, in transcript order. */
export function screenshotsOf(agentId: AgentId, transcript: readonly TranscriptItem[]): Screenshot[] {
  let shots = byTranscript.get(transcript);
  if (!shots) {
    shots = transcript.flatMap((item) => {
      if (item.kind !== "tool" || !item.result?.ok || !isScreenshotCall(item.call)) return [];
      const { call, result, key } = item;
      const at = item.finishedAt ?? item.at;
      return result.images.map((path) => ({
        agentId,
        key,
        callId: call.id,
        path,
        target: screenshotTarget(call),
        size: result.summary,
        at,
      }));
    });
    byTranscript.set(transcript, shots);
  }
  return shots;
}

/** Every screenshot of a thread's agents, oldest first. */
export function threadScreenshots(agents: readonly AgentState[]): Screenshot[] {
  return agents
    .flatMap((agent) => screenshotsOf(agent.info.id, agent.transcript))
    .sort((a, b) => Number(a.key) - Number(b.key));
}

/** A target as a short caption: host and path for URLs, the label for artifacts, else as given. */
export function formatTarget(target: string): string {
  if (!/^[a-z][a-z\d+.-]*:\/\//i.test(target)) return artifactLabel(target);
  try {
    const url = new URL(target);
    if (url.protocol === "file:") return decodeURI(url.pathname);
    const path = url.pathname === "/" ? "" : url.pathname;
    return `${url.host}${path}${url.search}${url.hash}`;
  } catch {
    return target;
  }
}

/**
 * The tool's note when a capture came out one flat color (its summary then ends in "blank", and
 * the note is the output's first line), else null.
 */
export function blankNote(result: ToolResult): string | null {
  if (!/\bblank$/.test(result.summary)) return null;
  return result.output.split("\n", 1)[0].trim() || "The page rendered blank.";
}

/** Pixel dimensions from a summary like "1280×800" (or "1280x800"), if it holds them. */
export function parseSize(summary: string): { width: number; height: number } | null {
  const match = summary.match(/(\d+)\s*[×x]\s*(\d+)/);
  if (!match) return null;
  const width = Number(match[1]);
  const height = Number(match[2]);
  return width > 0 && height > 0 ? { width, height } : null;
}
