// Mika: a small A2A 1.0 server (JSON-RPC binding, SSE streaming) on node:http.
// Usage: node tools/mika/server.ts  (or `pnpm mika` from the repo root). See README.md.
import { createHash, timingSafeEqual } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import {
  fileRequestStatus,
  newId,
  readMessage,
  readTaskId,
  RPC_ERROR,
  rpcError,
  rpcResult,
  status,
  TASK_STATE,
  type Incoming,
  type Task,
} from "./a2a.ts";
import { sharedNote } from "./files.ts";
import { ReplyError, type Replier, type Turn } from "./reply.ts";

export const DEFAULT_PORT = 4747;

/** Turns kept per conversation, so follow-ups have continuity without growing forever. */
const MAX_TURNS = 20;
const MAX_CONTEXTS = 200;
/** Finished tasks kept for `CancelTask` lookups. */
const MAX_TASKS = 500;
/** Room for the files Muon sends with a message. */
const MAX_BODY_BYTES = 16 * 1024 * 1024;
/** Muon answers at most this many file requests per reply. */
export const MAX_FILE_ROUNDS = 3;
/**
 * Tasks waiting for files. Their state can hold files from earlier rounds, so few are kept, and
 * not for long: an answer after that starts a new task.
 */
const MAX_WAITING = 50;
const WAITING_MS = 60 * 60 * 1000;

const AVATAR_PATH = join(import.meta.dirname, "avatar.png");

export interface MikaOptions {
  replier: Replier;
  /** 0 picks a free port. */
  port?: number;
  /** When set, `POST /a2a` requires `Authorization: Bearer <token>`. */
  token?: string | null;
}

export interface Mika {
  server: Server;
  /** `http://localhost:<port>`. */
  origin: string;
  close: () => Promise<void>;
}

interface TaskRecord {
  task: Task;
  abort: AbortController;
}

/** The reply text so far, streamed as one artifact across file-request rounds. */
interface Reply {
  artifactId: string;
  text: string;
  chunks: number;
}

/** A task that ended input-required, kept until Muon answers with the same `taskId`. */
interface Waiting {
  task: Task;
  reply: Reply;
  rounds: number;
  /** The question, for conversation memory once the task completes. */
  ask: string;
  /** Paths of every file shared so far in this task. */
  shared: string[];
  resume: unknown;
  since: number;
}

export async function startMika({ replier, port = DEFAULT_PORT, token = null }: MikaOptions): Promise<Mika> {
  const contexts = new Map<string, Turn[]>();
  const tasks = new Map<string, TaskRecord>();
  const waiting = new Map<string, Waiting>();
  const avatar = existsSync(AVATAR_PATH) ? readFileSync(AVATAR_PATH) : null;
  let origin = "";

  /** The waiting task `taskId` names, removed from the waiting list; null when unknown or expired. */
  function resumeWaiting(taskId: string | null): Waiting | null {
    const found = taskId ? waiting.get(taskId) : undefined;
    if (!found) return null;
    waiting.delete(found.task.id);
    return Date.now() - found.since < WAITING_MS ? found : null;
  }

  /**
   * Runs one task until it ends or asks for files, reporting each A2A stream event through
   * `emit`. A message answering a file request continues that task; one naming a task Mika no
   * longer has starts a new task in the same context, still with the files.
   */
  async function run(incoming: Incoming, emit: (result: object) => void): Promise<Task> {
    const resumed = resumeWaiting(incoming.taskId);
    const task: Task = resumed?.task ?? { id: newId("task"), contextId: incoming.contextId ?? newId("ctx"), status: status(TASK_STATE.working) };
    task.status = status(TASK_STATE.working);
    const record = { task, abort: new AbortController() };
    remember(tasks, task.id, record, MAX_TASKS);
    emit({ task: { id: task.id, contextId: task.contextId, status: task.status } });

    const ids = { taskId: task.id, contextId: task.contextId };
    const reply: Reply = resumed?.reply ?? { artifactId: newId("artifact"), text: "", chunks: 0 };
    const rounds = resumed?.rounds ?? 0;
    const ask = resumed?.ask ?? (incoming.ask || incoming.fileResponse?.summary || "");
    const shared = [...(resumed?.shared ?? []), ...incoming.files.map((file) => file.path)];
    // Only a client that understands file requests answers one, so a continuation implies it.
    const canRequestFiles = (incoming.fileRequests || resumed !== null) && rounds < MAX_FILE_ROUNDS;
    // Text after a pause continues the same artifact, after a paragraph break.
    let gap = reply.text !== "";
    // Held back one step, so the last chunk can carry `lastChunk: true`.
    let pending: string | null = null;
    const flush = (lastChunk: boolean) => {
      if (pending === null) return;
      const artifact = { artifactId: reply.artifactId, parts: [{ text: pending }] };
      emit({ artifactUpdate: { ...ids, artifact, append: reply.chunks > 0, lastChunk } });
      reply.chunks++;
      pending = null;
    };

    try {
      const request = await replier({
        incoming,
        history: contexts.get(task.contextId) ?? [],
        canRequestFiles,
        resume: resumed?.resume ?? null,
        signal: record.abort.signal,
        onText: (chunk) => {
          if (record.abort.signal.aborted || !chunk) return;
          flush(false);
          pending = gap ? `\n\n${chunk}` : chunk;
          gap = false;
          reply.text += pending;
        },
      });
      if (record.abort.signal.aborted) throw new Error("canceled");
      flush(true);
      if (reply.text) task.artifacts = [{ artifactId: reply.artifactId, parts: [{ text: reply.text }] }];
      if (request && canRequestFiles) {
        task.status = fileRequestStatus(request);
        const paused: Waiting = { task, reply, rounds: rounds + 1, ask, shared, resume: request.resume, since: Date.now() };
        remember(waiting, task.id, paused, MAX_WAITING);
      } else {
        task.status = status(TASK_STATE.completed);
        // Memory keeps a note of shared files, not their bytes.
        const question = [ask, sharedNote(shared)].filter(Boolean).join("\n\n");
        const turns: Turn[] = [...(contexts.get(task.contextId) ?? []), { role: "user", text: question }, { role: "assistant", text: reply.text }];
        remember(contexts, task.contextId, turns.slice(-MAX_TURNS), MAX_CONTEXTS);
      }
    } catch (error) {
      if (record.abort.signal.aborted) {
        task.status = status(TASK_STATE.canceled);
      } else {
        if (!(error instanceof ReplyError)) console.error("Mika: reply failed:", error);
        const message = error instanceof ReplyError ? error.message : "Mika hit an unexpected error. Its terminal has the details.";
        task.status = status(TASK_STATE.failed, message);
      }
    }
    emit({ statusUpdate: { ...ids, status: task.status } });
    return task;
  }

  async function handleRpc(req: IncomingMessage, res: ServerResponse): Promise<void> {
    if (token && !hasToken(req, token)) {
      res.writeHead(401, { "Content-Type": "application/json", "WWW-Authenticate": "Bearer" });
      res.end(JSON.stringify({ error: "unauthorized" }));
      return;
    }
    let body: unknown;
    try {
      body = JSON.parse(await readBody(req));
    } catch (error) {
      if (error instanceof BodyTooLarge) return sendJson(res, 413, { error: "request body too large" });
      return sendJson(res, 200, rpcError(null, RPC_ERROR.parse, "Parse error"));
    }
    const call = body && typeof body === "object" && !Array.isArray(body) ? (body as Record<string, unknown>) : null;
    if (!call || call.jsonrpc !== "2.0" || typeof call.method !== "string") {
      return sendJson(res, 200, rpcError(call?.id, RPC_ERROR.invalidRequest, "Invalid Request"));
    }
    const { id, method, params } = call;

    switch (method) {
      case "SendStreamingMessage": {
        const incoming = readMessage(params);
        if (typeof incoming === "string") return sendJson(res, 200, rpcError(id, RPC_ERROR.invalidParams, incoming));
        res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache", Connection: "keep-alive" });
        let taskId: string | null = null;
        // A client that hangs up stops the reply, like a cancel.
        res.on("close", () => {
          if (!res.writableEnded && taskId) tasks.get(taskId)?.abort.abort();
        });
        await run(incoming, (result) => {
          if ("task" in result) taskId = (result.task as Task).id;
          if (!res.writableEnded) res.write(`data: ${JSON.stringify(rpcResult(id, result))}\n\n`);
        });
        res.end();
        return;
      }
      case "SendMessage": {
        const incoming = readMessage(params);
        if (typeof incoming === "string") return sendJson(res, 200, rpcError(id, RPC_ERROR.invalidParams, incoming));
        const task = await run(incoming, () => {});
        return sendJson(res, 200, rpcResult(id, { task }));
      }
      case "CancelTask": {
        const taskId = readTaskId(params);
        const record = taskId ? tasks.get(taskId) : undefined;
        if (!record) return sendJson(res, 200, rpcError(id, RPC_ERROR.taskNotFound, "Task not found"));
        // A task waiting for files is interrupted, not finished, so it can still be canceled.
        const { state } = record.task.status;
        if (state !== TASK_STATE.working && state !== TASK_STATE.inputRequired) {
          return sendJson(res, 200, rpcError(id, RPC_ERROR.taskNotCancelable, "Task is not cancelable"));
        }
        record.task.status = status(TASK_STATE.canceled);
        record.abort.abort();
        waiting.delete(record.task.id);
        return sendJson(res, 200, rpcResult(id, record.task));
      }
      default:
        return sendJson(res, 200, rpcError(id, RPC_ERROR.methodNotFound, `Method not found: ${method}`));
    }
  }

  const server = createServer((req, res) => {
    const path = new URL(req.url ?? "/", "http://localhost").pathname;
    if (req.method === "GET" && path === "/.well-known/agent-card.json") return sendCard(req, res, agentCard(origin, { signedIn: Boolean(token) }));
    if (req.method === "GET" && path === "/avatar.png" && avatar) {
      res.writeHead(200, { "Content-Type": "image/png", "Content-Length": avatar.length, "Cache-Control": "max-age=3600" });
      return res.end(avatar);
    }
    if (req.method === "POST" && path === "/a2a") {
      return void handleRpc(req, res).catch((error) => {
        console.error("Mika: request failed:", error);
        if (!res.headersSent) sendJson(res, 500, { error: "internal error" });
        else res.end();
      });
    }
    sendJson(res, 404, { error: "not found" });
  });

  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "localhost", resolve);
  });
  origin = `http://localhost:${(server.address() as AddressInfo).port}`;

  return {
    server,
    origin,
    close: () =>
      new Promise((resolve) => {
        for (const record of tasks.values()) record.abort.abort();
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
}

/** The A2A 1.0 Agent Card. With `signedIn`, it declares the bearer token `MIKA_TOKEN` asks for. */
export function agentCard(origin: string, { signedIn = false }: { signedIn?: boolean } = {}): object {
  const security = signedIn
    ? {
        securitySchemes: { bearer: { httpAuthSecurityScheme: { scheme: "Bearer", description: "The MIKA_TOKEN Mika was started with." } } },
        securityRequirements: [{ schemes: { bearer: { list: [] } } }],
      }
    : {};
  return {
    name: "Mika",
    description:
      "A colleague at Muon who knows the org: people, teams, current projects, on-call and release process, and past decisions. Tag Mika into a thread to ask who owns something or where a project stands.",
    version: "1.0.0",
    provider: { organization: "Muon (fictional)", url: origin },
    supportedInterfaces: [{ url: `${origin}/a2a`, protocolBinding: "JSONRPC", protocolVersion: "1.0" }],
    iconUrl: `${origin}/avatar.png`,
    capabilities: { streaming: true, pushNotifications: false, extendedAgentCard: false },
    ...security,
    defaultInputModes: ["text/plain", "text/markdown", "application/json", "application/pdf", "image/png", "image/jpeg", "image/gif", "image/webp"],
    defaultOutputModes: ["text/markdown"],
    skills: [
      {
        id: "org-knowledge",
        name: "Who owns what",
        description: "Answers questions about Muon's people, teams, time zones and who owns which service or decision.",
        tags: ["org", "people", "ownership"],
        examples: ["Who should review a change to the rater?", "Is anyone on Ingest awake right now?"],
      },
      {
        id: "project-status",
        name: "Projects and process",
        description: "Explains where current projects stand, their dates and open questions, and how on-call, releases and the change freeze work.",
        tags: ["projects", "status", "process", "releases"],
        examples: ["Can multi-currency still make it before the freeze?", "Why did we pick ClickHouse?"],
      },
      {
        id: "code-review",
        name: "A second look at code",
        description: "Reviews code from the thread's worktree. Asks Muon for the files it needs; the user approves what's sent.",
        tags: ["code", "review"],
        examples: ["Can you review the tabs store?", "Does this change need Sofia's review?"],
      },
    ],
  };
}

/** Sets `key` in a Map used as a small LRU: re-inserted keys move to the end, and the oldest go past `limit`. */
function remember<V>(map: Map<string, V>, key: string, value: V, limit: number): void {
  map.delete(key);
  map.set(key, value);
  for (const oldest of map.keys()) {
    if (map.size <= limit) break;
    map.delete(oldest);
  }
}

function hasToken(req: IncomingMessage, token: string): boolean {
  const presented = /^Bearer\s+(.+)$/i.exec(req.headers.authorization ?? "")?.[1]?.trim() ?? "";
  const digest = (s: string) => createHash("sha256").update(s).digest();
  return timingSafeEqual(digest(presented), digest(token));
}

class BodyTooLarge extends Error {}

async function readBody(req: IncomingMessage): Promise<string> {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > MAX_BODY_BYTES) throw new BodyTooLarge();
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

/** The card, cacheable for five minutes, with an ETag so clients can revalidate (A2A §8.6). */
function sendCard(req: IncomingMessage, res: ServerResponse, card: object): void {
  const body = JSON.stringify(card);
  const etag = `"${createHash("sha256").update(body).digest("base64url").slice(0, 16)}"`;
  const headers = { "Cache-Control": "max-age=300", ETag: etag };
  if (req.headers["if-none-match"] === etag) {
    res.writeHead(304, headers);
    return void res.end();
  }
  res.writeHead(200, { ...headers, "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) });
  res.end(body);
}

function sendJson(res: ServerResponse, code: number, value: unknown): void {
  const body = JSON.stringify(value);
  res.writeHead(code, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) });
  res.end(body);
}

if (import.meta.main) {
  const { claudeReplier, findApiKey } = await import("./claude.ts");
  const port = Number(process.env.MIKA_PORT) || DEFAULT_PORT;
  const mika = await startMika({ replier: claudeReplier(), port, token: process.env.MIKA_TOKEN || null });
  const keyNote = findApiKey() ? "" : " (no Anthropic API key yet: set ANTHROPIC_API_KEY or add one in Muon's settings)";
  console.log(`Mika is listening on ${mika.origin}/a2a${keyNote}`);
}
