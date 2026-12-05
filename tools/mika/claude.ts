// Mika's replies from Claude: the official SDK, streaming, adaptive thinking, and the org
// knowledge as one cached system block. The key comes from the environment or Muon's config.
// When the client allows it, Claude can pause a reply to ask Muon for files (`request_files`).
import Anthropic from "@anthropic-ai/sdk";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { FileRequest, Incoming } from "./a2a.ts";
import { fileBlocks } from "./files.ts";
import { loadOrg, systemPrompt, turnText } from "./prompt.ts";
import { ReplyError, type Replier } from "./reply.ts";

export const MODEL = "claude-opus-5-5";

const MISSING_KEY =
  "Mika has no Anthropic API key. Set ANTHROPIC_API_KEY before `pnpm mika`, or add a key in Muon's settings (saved as apiKeys.anthropic in ~/.muon/config.json).";

/** `ANTHROPIC_API_KEY`, else `apiKeys.anthropic` in `~/.muon/config.json`. Never logged. */
export function findApiKey(): string | null {
  const fromEnv = process.env.ANTHROPIC_API_KEY?.trim();
  if (fromEnv) return fromEnv;
  try {
    const config = JSON.parse(readFileSync(join(homedir(), ".muon", "config.json"), "utf8"));
    const key = config?.apiKeys?.anthropic;
    return typeof key === "string" && key.trim() ? key.trim() : null;
  } catch {
    return null;
  }
}

/** Most paths or globs one request may name, per Muon's convention. */
export const MAX_REQUESTED_PATHS = 20;

/** Extra model turns when Claude calls `request_files` while it can't (bad input, no rounds left); bounds the loop. */
const MAX_LOCAL_RETRIES = 2;

// Offered only when the client understands file requests. Its input is small, so it stays
// buffered (no eager input streaming) and the API validates it against the strict schema.
const REQUEST_FILES: Anthropic.Beta.BetaTool = {
  name: "request_files",
  description:
    "Ask Muon for files from the thread's worktree (the user's code). The user approves what's sent and may decline some. Use it when answering needs code you haven't seen. Name specific paths, or tight globs with *, ** and ?, at most 20. Your reply pauses until the files arrive; anything you wrote before calling it stays as the start of your reply.",
  input_schema: {
    type: "object",
    properties: {
      paths: { type: "array", items: { type: "string" }, description: "Worktree-relative paths or globs, e.g. src/store/tabs.ts or src/**/*.test.ts." },
      reason: { type: "string", description: "One short line the user sees, e.g. \"To review the tabs store\"." },
    },
    required: ["paths", "reason"],
    additionalProperties: false,
  },
  strict: true,
};

/** Where a paused reply picks up: the conversation so far, ending with the turn that called `request_files`. */
interface Resume {
  messages: Anthropic.Beta.BetaMessageParam[];
  toolUseId: string;
}

/**
 * A replier backed by Claude. The org files are read once, here; the key is looked up per
 * request, so adding one doesn't need a restart.
 */
export function claudeReplier(): Replier {
  const system: Anthropic.Beta.BetaTextBlockParam[] = [
    { type: "text", text: systemPrompt(loadOrg()), cache_control: { type: "ephemeral" } },
  ];
  let client: { key: string; sdk: Anthropic } | null = null;

  return async ({ incoming, history, canRequestFiles, resume, signal, onText }) => {
    const key = findApiKey();
    if (!key) throw new ReplyError(MISSING_KEY);
    if (client?.key !== key) client = { key, sdk: new Anthropic({ apiKey: key }) };

    const paused = resume as Resume | null;
    const messages: Anthropic.Beta.BetaMessageParam[] = paused
      ? [...paused.messages, { role: "user", content: [toolResult(paused.toolUseId, incoming, canRequestFiles)] }]
      : [...history.map((turn) => ({ role: turn.role, content: turn.text })), { role: "user", content: [...fileBlocks(incoming.files), { type: "text", text: turnText(incoming) }] }];
    // Once the conversation holds a request_files call, the tool stays defined so the request stays valid.
    const tools = canRequestFiles || paused ? [REQUEST_FILES] : undefined;

    // A second model turn in the same reply starts after a paragraph break.
    let wrote = false;
    let gap = false;
    try {
      for (let retries = 0; ; retries++) {
        const stream = client.sdk.beta.messages.stream(
          {
            model: MODEL,
            max_tokens: 16000,
            thinking: { type: "adaptive" },
            output_config: { effort: "medium" },
            // Retry a safety decline on Anthropic's recommended fallback model instead of failing.
            betas: ["server-side-fallback-2026-07-01"],
            fallbacks: "default",
            system,
            messages,
            ...(tools && { tools, tool_choice: { type: "auto", disable_parallel_tool_use: true } }),
          },
          { signal },
        );
        for await (const event of stream) {
          if (event.type !== "content_block_delta" || event.delta.type !== "text_delta") continue;
          if (gap) onText("\n\n");
          gap = false;
          wrote = true;
          onText(event.delta.text);
        }
        const final = await stream.finalMessage();
        if (final.stop_reason === "refusal") throw new ReplyError("Mika can't help with that one.");
        const call = final.content.find((block) => block.type === "tool_use" && block.name === REQUEST_FILES.name);
        if (final.stop_reason !== "tool_use" || call?.type !== "tool_use") return;

        // Thinking blocks go back unchanged, so the whole assistant turn is kept as it came.
        messages.push({ role: "assistant", content: final.content });
        const request = readFileRequest(call.input);
        if (typeof request !== "string" && canRequestFiles) return { ...request, resume: { messages, toolUseId: call.id } satisfies Resume };
        if (retries >= MAX_LOCAL_RETRIES) throw new ReplyError("Mika couldn't finish this reply without more files.");
        const error = typeof request === "string" ? request : "No more files can be requested for this reply. Answer with what you have, and say what you couldn't check.";
        messages.push({ role: "user", content: [{ type: "tool_result", tool_use_id: call.id, is_error: true, content: error }] });
        gap = wrote;
      }
    } catch (error) {
      throw signal.aborted ? error : explain(error);
    }
  };
}

/** Validates `request_files` input; a string says what's wrong, for Claude to fix. */
export function readFileRequest(input: unknown): FileRequest | string {
  const { paths, reason } = (input ?? {}) as { paths?: unknown; reason?: unknown };
  const clean = Array.isArray(paths) ? paths.filter((p): p is string => typeof p === "string" && p.trim() !== "").map((p) => p.trim()) : [];
  if (clean.length === 0) return "paths must list at least one path or glob.";
  if (clean.length > MAX_REQUESTED_PATHS) return `Ask for at most ${MAX_REQUESTED_PATHS} paths or globs; use tighter globs.`;
  return { paths: clean, reason: typeof reason === "string" && reason.trim() ? reason.trim() : "To answer the question" };
}

/** The answer to a `request_files` call: Muon's summary, then the files, inside the tool result. */
function toolResult(toolUseId: string, incoming: Incoming, canRequestFiles: boolean): Anthropic.Beta.BetaToolResultBlockParam {
  const response = incoming.fileResponse;
  const notSent = response?.notSent.map((f) => `${f.path} (${f.reason})`).join(", ");
  const summary = response?.summary ?? (notSent ? `Not sent: ${notSent}.` : `Sent ${incoming.files.length} files.`);
  const limit = canRequestFiles ? "" : " That was your last file request for this reply.";
  const ask = incoming.ask ? `\n\nThe user added: ${incoming.ask}` : "";
  return { type: "tool_result", tool_use_id: toolUseId, content: [{ type: "text", text: `${summary}${limit}${ask}` }, ...fileBlocks(incoming.files)] };
}

/** SDK errors as short lines for the thread; anything unexpected passes through. */
function explain(error: unknown): unknown {
  if (error instanceof Anthropic.AuthenticationError) {
    return new ReplyError("Anthropic rejected Mika's API key. Check ANTHROPIC_API_KEY or apiKeys.anthropic in ~/.muon/config.json.");
  }
  if (error instanceof Anthropic.RateLimitError) return new ReplyError("Mika is rate limited by the Anthropic API. Try again in a minute.");
  if (error instanceof Anthropic.APIConnectionError) return new ReplyError("Mika couldn't reach the Anthropic API.");
  if (error instanceof Anthropic.APIError) return new ReplyError(`The Anthropic API returned an error (${error.status ?? "no status"}).`);
  return error;
}
