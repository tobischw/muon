// What `?hover=<thread id>` gives that thread so its card has something to show: a transcript with
// tool calls (a few failed), usage on it and its subagents, its context, and priced models.
import type { ModelInfo, ToolCall } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import { MODELS } from "./fixtures";

const now = Date.now();
let seq = 0;

export const PRICED_MODELS: ModelInfo[] = MODELS.map((m) => ({
  ...m,
  pricing: m.id.includes("haiku")
    ? { input: 1, output: 5, cacheRead: 0.1, cacheWrite: 1.25 }
    : { input: 5, output: 25, cacheRead: 0.5, cacheWrite: 6.25 },
}));

/** A transcript item without its key and time, per kind. */
type Body = TranscriptItem extends infer T ? (T extends TranscriptItem ? Omit<T, "key" | "at"> : never) : never;

function item(body: Body, minutesAgo: number): TranscriptItem {
  return { ...body, key: `stats-${seq++}`, at: now - minutesAgo * 60_000 } as TranscriptItem;
}

function tool(name: string, ok: boolean, minutesAgo: number, path?: string): TranscriptItem {
  const call: ToolCall = { id: `stats-call-${seq}`, name, title: name, detail: null, childAgentId: null };
  const patch = path ? { path, before: "", after: "" } : null;
  return item({ kind: "tool", call, result: { callId: call.id, ok, summary: "", output: "", patch, images: [] }, finishedAt: null }, minutesAgo);
}

function transcript(): TranscriptItem[] {
  const items: TranscriptItem[] = [item({ kind: "user", turn: 1, text: "Refresh the landing page", attachments: [] }, 19)];
  const calls: [string, number][] = [["read_file", 14], ["bash", 12], ["grep", 6], ["edit_file", 7], ["write_file", 2]];
  for (const [name, count] of calls) {
    for (let i = 0; i < count; i++) {
      const failed = (name === "bash" && i % 5 === 4) || (name === "edit_file" && i === 3);
      items.push(tool(name, !failed, 18 - i * 0.5, name === "edit_file" || name === "write_file" ? `site/src/file-${i}.tsx` : undefined));
    }
    items.push(item({ kind: "text", text: "Done with that part." }, 10));
  }
  items.push(item({ kind: "checkpoint", turn: 1, sha: "a1b2c3" }, 9));
  items.push(item({ kind: "user", turn: 2, text: "Tighten the hero copy", attachments: [] }, 8));
  items.push(item({ kind: "text", text: "Tightened it." }, 4));
  return items;
}

/** `agents` with the thread `id` and its subagents filled in. */
export function withStats(agents: Record<string, AgentState>, id: string): Record<string, AgentState> {
  const thread = agents[id];
  if (!thread) return agents;
  const next = { ...agents };
  next[id] = {
    ...thread,
    transcript: transcript(),
    usage: { inputTokens: 38_000, outputTokens: 41_000, cacheReadTokens: 1_120_000, cacheWriteTokens: 96_000 },
    context: { model: thread.info.options.model, promptTokens: 86_000, cachedTokens: 80_000, turnOutputTokens: 1_200, contextWindow: 200_000, maxOutputTokens: 32_000, compactAt: 160_000 },
  };
  thread.children.forEach((child, i) => {
    next[child] = {
      ...agents[child],
      usage: { inputTokens: 12_000, outputTokens: 4_000, cacheReadTokens: 90_000, cacheWriteTokens: 20_000 },
      transcript: [tool("read_file", true, 15 - i), tool("glob", i !== 1, 14 - i), tool("grep", true, 13 - i)],
    };
  });
  return next;
}
