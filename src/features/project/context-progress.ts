// What a context agent is doing, derived from its transcript: phase, stats and recent steps. Pure.
import type { ProjectContext } from "@/lib/protocol";
import { isActive, type AgentState, type TranscriptItem } from "@/store/agents";

/** Exploring → Writing → Saved, or it ended early. */
export type ContextPhase = "exploring" | "writing" | "saved" | "failed" | "stopped";

export interface ContextStep {
  key: string;
  /** Tool name, for the icon. */
  tool: string;
  /** The path or pattern the call was about, else its title. */
  target: string;
  /** Null while the call runs. */
  summary: string | null;
  /** Null while the call runs. */
  ok: boolean | null;
}

export interface ContextProgress {
  phase: ContextPhase;
  filesRead: number;
  searches: number;
  folders: number;
  /** The most recent tool calls, oldest first. */
  steps: ContextStep[];
  /** The reply after the last tool call: the document as it is written. */
  draft: string;
  error: string | null;
}

const SEARCH_TOOLS: ReadonlySet<string> = new Set(["glob", "grep"]);
/** How each read-only tool titles its calls (see crates/muon-harness/src/tools). */
const TITLE_VERBS: Readonly<Record<string, string>> = { read_file: "Read ", glob: "Find ", grep: "Search " };
const GLOB_CHARS = /[*?[\]{}]/;
/** Long enough that it isn't a "let me look around" preamble before more tool calls. */
const DOCUMENT_MIN_CHARS = 400;

export function contextProgress(agent: AgentState, stepCount = 5): ContextProgress {
  const items = currentTurn(agent.transcript);
  const files = new Set<string>();
  const folders = new Set<string>();
  const steps: ContextStep[] = [];
  let searches = 0;
  let lastTool = -1;

  items.forEach((item, index) => {
    if (item.kind !== "tool") return;
    lastTool = index;
    const { call, result } = item;
    const target = callTarget(call.name, call.title, agent.info.cwd);
    steps.push({ key: item.key, tool: call.name, target: target ?? call.title, summary: result?.summary ?? null, ok: result?.ok ?? null });
    if (SEARCH_TOOLS.has(call.name)) {
      searches++;
      const folder = target && call.name === "glob" ? staticFolder(target) : null;
      if (folder !== null) folders.add(folder);
    } else if (call.name === "read_file" && target && result?.ok !== false) {
      files.add(target);
      folders.add(dirname(target));
    }
  });

  const draft = items
    .slice(lastTool + 1)
    .flatMap((item) => (item.kind === "text" ? [item.text] : []))
    .join("");

  return {
    phase: phaseOf(agent, draft),
    filesRead: files.size,
    searches,
    folders: folders.size,
    steps: steps.slice(-stepCount),
    draft,
    error: errorOf(agent),
  };
}

/** For the agent's tree row: "Exploring · 23 files". */
export function contextLine(progress: ContextProgress): string {
  const files = count(progress.filesRead, "file");
  switch (progress.phase) {
    case "exploring":
      return progress.filesRead > 0 ? `Exploring · ${files}` : "Exploring";
    case "writing":
      return `Writing · ${files}`;
    case "saved":
      return `Saved · ${files}`;
    case "failed":
      return progress.error ?? "Failed";
    case "stopped":
      return "Stopped";
  }
}

/** How long the success state shows after the agent goes idle. */
export const SAVED_SHOWN_MS = 5000;

/** Which card the overview shows for the project's latest context agent, if any. */
export type BuildCard = "building" | "saved" | "ended";

export function buildCard(agent: AgentState, phase: ContextPhase, context: ProjectContext | null, now: number): BuildCard | null {
  if (isActive(agent.status)) return "building";
  const endedAt = agent.endedAt ?? 0;
  if (phase === "saved") {
    if (now - endedAt >= SAVED_SHOWN_MS) return null;
    // Until the refetched document is this agent's, it is still being saved.
    return context?.agentId === agent.info.id ? "saved" : "building";
  }
  if (phase === "failed" || phase === "stopped") {
    // A document saved after the failure (by the user, or another build) makes it moot.
    return context && context.updatedAt >= endedAt ? null : "ended";
  }
  return null;
}

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

function phaseOf(agent: AgentState, draft: string): ContextPhase {
  switch (agent.status) {
    case "failed":
      return "failed";
    case "cancelled":
    case "interrupted":
      return "stopped";
    case "idle":
    case "done":
      return agent.endedAt === null ? "exploring" : "saved";
    default:
      return looksLikeDocument(draft) ? "writing" : "exploring";
  }
}

/** The document opens with a heading; a short note before more tool calls doesn't. */
function looksLikeDocument(draft: string): boolean {
  return /^#{1,6}\s/m.test(draft) || draft.trim().length >= DOCUMENT_MIN_CHARS;
}

function errorOf(agent: AgentState): string | null {
  if (agent.status !== "failed") return null;
  if (agent.outcome?.kind === "failed") return agent.outcome.error;
  return agent.activity;
}

/** Items since the last user message: the build in progress, or the one that ended. */
function currentTurn(transcript: TranscriptItem[]): TranscriptItem[] {
  for (let i = transcript.length - 1; i >= 0; i--) {
    if (transcript[i].kind === "user") return transcript.slice(i + 1);
  }
  return transcript;
}

/** The path or pattern in a call's title ("Read src/main.rs" → "src/main.rs"), relative to the project. */
function callTarget(tool: string, title: string, cwd: string): string | null {
  const verb = TITLE_VERBS[tool];
  if (!verb || !title.startsWith(verb)) return null;
  const raw = title.slice(verb.length).trim();
  if (!raw) return null;
  if (tool === "grep") return raw;
  const root = cwd.endsWith("/") ? cwd : `${cwd}/`;
  const relative = raw.startsWith(root) ? raw.slice(root.length) : raw;
  return relative.replace(/^(\.\/)+/, "") || ".";
}

/** "src/main.rs" → "src"; a file at the root → ".". */
function dirname(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash > 0 ? path.slice(0, slash) : ".";
}

/** The folder a glob is confined to, from its leading segments without wildcards: "src/lib/*.rs" → "src/lib". */
function staticFolder(pattern: string): string | null {
  const parts = pattern.split("/");
  const fixed: string[] = [];
  for (const part of parts.slice(0, -1)) {
    if (GLOB_CHARS.test(part)) break;
    fixed.push(part);
  }
  const folder = fixed.filter((p) => p !== ".").join("/");
  return folder || null;
}
