// The slice of A2A 1.0 (JSON-RPC binding) Mika speaks: reading an incoming message, and the
// task, artifact and status objects it answers with. Also Muon's file-sharing convention on top
// of it (file parts in, a `muonFileRequest` data part out). Pure, so the server and tests share it.

export const TASK_STATE = {
  working: "TASK_STATE_WORKING",
  completed: "TASK_STATE_COMPLETED",
  failed: "TASK_STATE_FAILED",
  canceled: "TASK_STATE_CANCELED",
  inputRequired: "TASK_STATE_INPUT_REQUIRED",
} as const;

export type TaskState = (typeof TASK_STATE)[keyof typeof TASK_STATE];

/** JSON-RPC 2.0 and A2A error codes. */
export const RPC_ERROR = {
  parse: -32700,
  invalidRequest: -32600,
  methodNotFound: -32601,
  invalidParams: -32602,
  taskNotFound: -32001,
  taskNotCancelable: -32002,
} as const;

export interface TextPart {
  text: string;
}

export interface DataPart {
  data: Record<string, unknown>;
  mediaType: "application/json";
}

export interface Status {
  state: TaskState;
  timestamp: string;
  message?: { messageId: string; role: "ROLE_AGENT"; parts: (TextPart | DataPart)[] };
}

export interface Artifact {
  artifactId: string;
  parts: TextPart[];
}

export interface Task {
  id: string;
  contextId: string;
  status: Status;
  artifacts?: Artifact[];
}

/** What Muon tells Mika about the thread it was mentioned in. */
export interface Thread {
  id: string | null;
  title: string | null;
}

export interface Participant {
  name: string;
  kind: string | null;
}

/** A file from the thread's worktree, as Muon sent it. */
export interface SharedFile {
  /** Worktree-relative. */
  path: string;
  mediaType: string;
  /** The contents, base64. */
  bytes: string;
}

/** Muon's answer to a file request: what it sent, and what it didn't and why. */
export interface FileResponse {
  /** Muon's one-line summary, e.g. "Sent 2 of 3 files: … Not sent: .env (the user declined)." */
  summary: string | null;
  sent: string[];
  notSent: { path: string; reason: string }[];
}

/** Files Mika asks Muon for: worktree-relative paths or globs (`*`, `**`, `?`). */
export interface FileRequest {
  paths: string[];
  reason: string;
}

/** An incoming message, reduced to what Mika answers from. */
export interface Incoming {
  contextId: string | null;
  /** Set when the message continues a task that asked for files. */
  taskId: string | null;
  /** The shared Muon thread transcript, when the client sent one. */
  transcript: string | null;
  /** What's being asked of Mika now. Empty on a file-request continuation. */
  ask: string;
  thread: Thread | null;
  participants: Participant[];
  files: SharedFile[];
  /** Muon's note on files that came with a first message (what was sent, what wasn't). Information, not the ask. */
  filesNote: string | null;
  /** Set when the message answers Mika's file request. */
  fileResponse: FileResponse | null;
  /** The client understands file requests (`metadata.muon.fileRequests`). */
  fileRequests: boolean;
}

/**
 * Reads `params.message`. Lenient about dialect: 1.0 member-tagged parts (`{ text }`, `{ raw }`,
 * `{ data }`) and 0.3 kind-tagged ones (`{ kind: "text" | "file" | "data", … }`) both count.
 * Returns an error string when there's nothing to answer.
 */
export function readMessage(params: unknown): Incoming | string {
  const message = record(record(params)?.message);
  if (!message) return "params.message is missing";
  const parts = Array.isArray(message.parts) ? message.parts.map(record) : [];
  let transcript: string | null = null;
  let filesNote: string | null = null;
  let summary: string | null = null;
  let answer: Record<string, unknown> | null = null;
  const asks: string[] = [];
  const files: SharedFile[] = [];
  for (const part of parts) {
    if (!part) continue;
    const file = readFile(part);
    if (file) files.push(file);
    const data = part.kind === undefined || part.kind === "data" ? record(part.data) : null;
    answer = record(data?.muonFileResponse) ?? answer;
    if (typeof part.text !== "string" || (part.kind !== undefined && part.kind !== "text")) continue;
    const text = part.text.trim();
    const role = record(record(part.metadata)?.muon)?.part;
    if (role === "context") transcript = text || null;
    else if (role === "files") filesNote = text || null;
    else if (role === "fileResponse") summary = text || null;
    else if (text) asks.push(text);
  }
  const fileResponse = summary !== null || answer !== null ? readFileResponse(summary, answer) : null;
  if (asks.length === 0 && !fileResponse) return "the message has no text to answer";

  const muon = record(record(message.metadata)?.muon);
  const thread = record(muon?.thread);
  const participants = Array.isArray(muon?.participants) ? muon.participants.map(record) : [];
  return {
    contextId: stringOrNull(message.contextId),
    taskId: stringOrNull(message.taskId),
    transcript,
    ask: asks.join("\n\n"),
    thread: thread ? { id: stringOrNull(thread.id), title: stringOrNull(thread.title) } : null,
    participants: participants.flatMap((p) => (p && typeof p.name === "string" ? [{ name: p.name, kind: stringOrNull(p.kind) }] : [])),
    files,
    filesNote,
    fileResponse,
    fileRequests: muon?.fileRequests === true,
  };
}

/** A 1.0 `{ raw, filename, mediaType }` part or a 0.3 `{ kind: "file", file: { name, mimeType, bytes } }` one. */
function readFile(part: Record<string, unknown>): SharedFile | null {
  const legacy = part.kind === "file" ? record(part.file) : null;
  const bytes = legacy ? legacy.bytes : part.raw;
  if (typeof bytes !== "string") return null;
  const path = stringOrNull(record(record(part.metadata)?.muon)?.path) ?? stringOrNull(legacy ? legacy.name : part.filename);
  const mediaType = stringOrNull(legacy ? legacy.mimeType : part.mediaType) ?? "application/octet-stream";
  return path ? { path, mediaType, bytes } : null;
}

function readFileResponse(summary: string | null, answer: Record<string, unknown> | null): FileResponse {
  const sent = Array.isArray(answer?.sent) ? answer.sent.filter((p): p is string => typeof p === "string") : [];
  const notSent = (Array.isArray(answer?.notSent) ? answer.notSent.map(record) : []).flatMap((entry) =>
    entry && typeof entry.path === "string" ? [{ path: entry.path, reason: stringOrNull(entry.reason) ?? "not sent" }] : [],
  );
  return { summary, sent, notSent };
}

/** The task id a `CancelTask` call names: `id` in 1.0, or a `tasks/<id>` resource name. */
export function readTaskId(params: unknown): string | null {
  const p = record(params);
  if (typeof p?.id === "string") return p.id;
  if (typeof p?.name === "string") return p.name.replace(/^tasks\//, "");
  return null;
}

export function status(state: TaskState, failure?: string): Status {
  const result: Status = { state, timestamp: new Date().toISOString() };
  if (failure) result.message = { messageId: newId("msg"), role: "ROLE_AGENT", parts: [{ text: failure }] };
  return result;
}

/** Input-required with a `muonFileRequest` data part, and a line for clients that only show text. */
export function fileRequestStatus(request: FileRequest): Status {
  return {
    state: TASK_STATE.inputRequired,
    timestamp: new Date().toISOString(),
    message: {
      messageId: newId("msg"),
      role: "ROLE_AGENT",
      parts: [
        { text: `Mika asked to see ${request.paths.join(", ")}: ${request.reason}` },
        { data: { muonFileRequest: { paths: request.paths, reason: request.reason } }, mediaType: "application/json" },
      ],
    },
  };
}

export function rpcResult(id: unknown, result: unknown): object {
  return { jsonrpc: "2.0", id: id ?? null, result };
}

export function rpcError(id: unknown, code: number, message: string): object {
  return { jsonrpc: "2.0", id: id ?? null, error: { code, message } };
}

export function newId(prefix: string): string {
  return `${prefix}-${crypto.randomUUID()}`;
}

function record(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function stringOrNull(value: unknown): string | null {
  return typeof value === "string" && value ? value : null;
}
