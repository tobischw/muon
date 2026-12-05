// One frame's end of the postMessage protocol (docs/extensions-design.md §7, §8): it accepts
// messages only from its own frame, caps their size and rate, checks each call's permission, then
// hands it to the host. It also calls the frame (init, commands, hooks) and sends it events.
import {
  HOST_LIMITS,
  HOST_PROTOCOL_VERSION,
  type EventMessage,
  type FrameEvents,
  type FrameMethod,
  type FrameMethods,
  type HostError,
  type HostErrorCode,
  type HostMethod,
} from "@/lib/extension-host-api";
import { checkCall, type FrameIdentity } from "./permissions";

/** Thrown by a host method to answer with a specific error code. */
export class HostCallError extends Error {
  constructor(
    readonly code: HostErrorCode,
    message: string,
  ) {
    super(message);
  }
}

/** The engine's errors for a missing permission start with this (`extension_host.rs`). */
const ENGINE_PERMISSION_DENIED = "Permission denied";

/** What a failed host method answers with. */
export function toHostError(err: unknown): HostError {
  if (err instanceof HostCallError) return { code: err.code, message: err.message };
  const message = err instanceof Error ? err.message : String(err);
  return { code: message.startsWith(ENGINE_PERMISSION_DENIED) ? "permission_denied" : "internal", message };
}

/** The part of a `MessageEvent` the bridge reads. */
export interface IncomingMessage {
  source: unknown;
  data: unknown;
}

/** Where messages to the frame go: its `contentWindow`. */
export interface FramePort {
  postMessage(message: unknown, targetOrigin: string): void;
}

export interface BridgeOptions {
  identity: FrameIdentity;
  /** The frame's window, or null while it has none. Messages from anything else are ignored. */
  port: () => FramePort | null;
  /** Carries out a call that passed the checks. */
  handle: (method: HostMethod, params: Record<string, unknown>) => Promise<unknown>;
  now?: () => number;
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

function messageSize(data: unknown): number | null {
  try {
    const json = JSON.stringify(data);
    return json === undefined ? null : new TextEncoder().encode(json).length;
  } catch {
    return null;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export class FrameBridge {
  readonly identity: FrameIdentity;
  private readonly port: () => FramePort | null;
  private readonly handle: BridgeOptions["handle"];
  private readonly now: () => number;
  private readonly recentCalls: number[] = [];
  private readonly pending = new Map<number, PendingCall>();
  private nextId = 1;
  private disposed = false;

  constructor(options: BridgeOptions) {
    this.identity = options.identity;
    this.port = options.port;
    this.handle = options.handle;
    this.now = options.now ?? Date.now;
  }

  /** Handles a `message` event from the window; ignores anything not from this frame. */
  receive(event: IncomingMessage): void {
    const port = this.port();
    if (this.disposed || !port || event.source !== port) return;
    const data = event.data;
    if (!isRecord(data) || data.muon !== HOST_PROTOCOL_VERSION || typeof data.id !== "number") return;
    const size = messageSize(data);
    if (size === null || size > HOST_LIMITS.maxMessageBytes) {
      if (typeof data.method === "string") this.reply(data.id, { code: "invalid", message: "Message too large, or not JSON" });
      return;
    }
    if (typeof data.method === "string") void this.answer(data.id, data.method, data.params);
    else if ("result" in data || "error" in data) this.settle(data.id, data);
  }

  /** Calls the frame and waits for its answer, failing after `timeoutMs`. */
  call<M extends FrameMethod>(method: M, params: FrameMethods[M]["params"], timeoutMs: number): Promise<FrameMethods[M]["result"]> {
    if (this.disposed) return Promise.reject(new Error("The frame is closed"));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`The frame didn't answer "${method}" in time`));
      }, timeoutMs);
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject, timer });
      this.post({ muon: HOST_PROTOCOL_VERSION, id, method, params });
    });
  }

  emit<E extends keyof FrameEvents>(event: E, data: FrameEvents[E]): void {
    if (this.disposed) return;
    this.post({ muon: HOST_PROTOCOL_VERSION, event, data } as EventMessage);
  }

  /** Stops answering and fails every call waiting on the frame. */
  dispose(): void {
    this.disposed = true;
    for (const call of this.pending.values()) {
      clearTimeout(call.timer);
      call.reject(new Error("The frame is closed"));
    }
    this.pending.clear();
  }

  private async answer(id: number, method: string, params: unknown): Promise<void> {
    if (this.overRateLimit()) {
      this.reply(id, { code: "rate_limited", message: `More than ${HOST_LIMITS.callsPerSecond} calls a second` });
      return;
    }
    const refused = checkCall(this.identity, method, params);
    if (refused) {
      this.reply(id, refused);
      return;
    }
    try {
      const result = await this.handle(method as HostMethod, (params ?? {}) as Record<string, unknown>);
      this.reply(id, undefined, result);
    } catch (err) {
      this.reply(id, toHostError(err));
    }
  }

  private overRateLimit(): boolean {
    const now = this.now();
    while (this.recentCalls.length > 0 && now - this.recentCalls[0] >= 1000) this.recentCalls.shift();
    if (this.recentCalls.length >= HOST_LIMITS.callsPerSecond) return true;
    this.recentCalls.push(now);
    return false;
  }

  private settle(id: number, data: Record<string, unknown>): void {
    const call = this.pending.get(id);
    if (!call) return;
    this.pending.delete(id);
    clearTimeout(call.timer);
    if (isRecord(data.error)) call.reject(new Error(String(data.error.message ?? "The frame failed")));
    else call.resolve(data.result ?? null);
  }

  private reply(id: number, error?: HostError, result?: unknown): void {
    if (this.disposed) return;
    this.post(error ? { muon: HOST_PROTOCOL_VERSION, id, error } : { muon: HOST_PROTOCOL_VERSION, id, result: result ?? null });
  }

  private post(message: unknown): void {
    // Sandboxed frames have an opaque origin, so "*" is the only target that reaches them. The frame
    // component disposes the bridge if the frame navigates away, so nothing reaches another page.
    this.port()?.postMessage(message, "*");
  }
}
