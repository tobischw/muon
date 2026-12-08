// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentEvent, Envelope } from "@/lib/protocol";
import type { AgentState, AgentsState } from "@/store/agents";

const toast = vi.hoisted(() => Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn(), warning: vi.fn() }));
const native = vi.hoisted(() => ({ isPermissionGranted: vi.fn(), requestPermission: vi.fn(), sendNotification: vi.fn() }));
const mocks = vi.hoisted(() => ({
  archiveThread: vi.fn(),
  openProjectOverview: vi.fn(),
  openAgent: vi.fn(),
  openPanel: vi.fn(),
  openProject: vi.fn(),
  setSectionOpen: vi.fn(),
  nativeEnabled: vi.fn(() => true),
  filesRead: 0,
}));
vi.mock("sonner", () => ({ toast }));
vi.mock("@tauri-apps/plugin-notification", () => native);
vi.mock("@/features/chat/actions", () => ({ archiveThread: mocks.archiveThread }));
vi.mock("@/features/project/actions", () => ({ openProjectOverview: mocks.openProjectOverview }));
vi.mock("@/features/project/context-progress", async (original) => ({
  ...(await original<typeof import("@/features/project/context-progress")>()),
  contextProgress: () => ({ filesRead: mocks.filesRead }),
}));
vi.mock("@/features/workspace/open", () => ({ openAgent: mocks.openAgent, openPanel: mocks.openPanel }));
vi.mock("@/features/workspace/tabs-store", () => ({ useTabs: { getState: () => ({ openProject: mocks.openProject }) } }));
vi.mock("@/features/preferences", () => ({ nativeNotificationsEnabled: mocks.nativeEnabled }));
vi.mock("./done-store", () => ({ DONE_TOAST_MS: 12_000, useDone: { getState: () => ({ setSectionOpen: mocks.setSectionOpen }) } }));

const { notifyOnEvent } = await import("./notifications");
const { seenAt } = await import("@/features/schedule/missed-reminders");

interface AgentFields {
  kind?: AgentState["info"]["kind"];
  status?: AgentState["status"];
  archived?: boolean;
  updatesContext?: boolean;
  scheduled?: boolean;
}

function state(...agents: [string, AgentFields][]): AgentsState {
  const entries = agents.map(([id, f]) => [
    id,
    {
      info: { id, rootId: id, projectId: `proj-${id}`, title: `Task ${id}`, kind: f.kind ?? "thread", updatesContext: f.updatesContext },
      status: f.status ?? "working",
      archived: f.archived ?? false,
      schedule: f.scheduled ? { state: "fired" } : null,
    },
  ]);
  return { agents: Object.fromEntries(entries), lastSeq: 0 } as unknown as AgentsState;
}

const env = (agentId: string, event: AgentEvent): Envelope => ({ seq: 1, agentId, at: 0, event }) as Envelope;
const permission = (title: string): AgentEvent =>
  ({ type: "permissionRequested", request: { id: "r", tool: "bash", title, detail: null, suggestedRule: null } }) as AgentEvent;
const question = (text: string): AgentEvent =>
  ({ type: "questionAsked", request: { id: "q", questions: [{ question: text, header: null, options: [], multiSelect: false }] } }) as AgentEvent;
const finished = (outcome: unknown): AgentEvent => ({ type: "finished", outcome }) as AgentEvent;
const idle: AgentEvent = { type: "status", status: "idle", activity: null } as AgentEvent;
const archived = (automatic: boolean, on = true): AgentEvent => ({ type: "archived", archived: on, automatic }) as AgentEvent;

/** The options of the only toast shown. */
function shown(kind: "success" | "error" | "warning") {
  const all = [toast, toast.success, toast.error, toast.warning].reduce((n, fn) => n + fn.mock.calls.length, 0);
  expect(all).toBe(1);
  const [headline, options] = toast[kind].mock.calls[0];
  return { headline, ...(options as { description?: string; action: { label: string; onClick: () => void }; cancel?: { label: string; onClick: () => void } }) };
}

const nothingShown = () => {
  for (const fn of [toast, toast.success, toast.error, toast.warning]) expect(fn).not.toHaveBeenCalled();
};

let focused = true;

beforeEach(() => {
  vi.clearAllMocks();
  mocks.filesRead = 0;
  mocks.nativeEnabled.mockReturnValue(true);
  focused = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("in-app notifications", () => {
  it("shows a reminder's message, quietly, and remembers it was announced", () => {
    const fired = { type: "reminderFired", reminderId: "r1", message: "Hi", reason: "It's 18:10" } as AgentEvent;
    notifyOnEvent({ ...env("a", fired), at: 1234 }, state(["a", { status: "idle" }]));
    expect(toast).toHaveBeenCalledTimes(1);
    const [headline, options] = toast.mock.calls[0] as [string, { description: string; action: { label: string; onClick: () => void } }];
    expect({ headline, description: options.description, label: options.action.label }).toEqual({ headline: "Hi", description: "Reminder", label: "Open" });
    options.action.onClick();
    expect(mocks.openAgent).toHaveBeenCalledWith("a");
    expect(seenAt()).toBe(1234);
  });

  it("warns about a problem a scheduled run reported, and only then", () => {
    const report = { type: "problemReported", report: { summary: "The deploy key is rejected" } } as AgentEvent;
    notifyOnEvent(env("a", report), state(["a", { scheduled: true }]));
    expect(shown("warning")).toMatchObject({ headline: "Task a reported a problem", description: "The deploy key is rejected", action: { label: "Open" } });

    vi.clearAllMocks();
    notifyOnEvent(env("b", report), state(["b", {}]));
    nothingShown();
  });

  it("ignores events of agents it doesn't know", () => {
    notifyOnEvent(env("x", permission("Run tests")), state());
    nothingShown();
  });

  it("warns when an agent needs a permission, with the request as detail", () => {
    notifyOnEvent(env("a", permission("Run `rm -rf build`")), state(["a", {}]));
    const t = shown("warning");
    expect(t).toMatchObject({ headline: "Task a needs you", description: "Run `rm -rf build`", action: { label: "Open" } });
    t.action.onClick();
    expect(mocks.openAgent).toHaveBeenCalledWith("a");
  });

  it("warns about a question with its first question, and offers to answer", () => {
    notifyOnEvent(env("a", question("Which database?")), state(["a", {}]));
    expect(shown("warning")).toMatchObject({ headline: "Task a has a question", description: "Which database?", action: { label: "Answer" } });
  });

  it("reports finished and failed runs, but not cancelled ones", () => {
    notifyOnEvent(env("a", finished({ kind: "done", summary: "ok" })), state(["a", {}]));
    expect(shown("success")).toMatchObject({ headline: "Task a is done", description: undefined, cancel: undefined });

    vi.clearAllMocks();
    notifyOnEvent(env("a", finished({ kind: "failed", error: "boom" })), state(["a", {}]));
    expect(shown("error").headline).toBe("Task a failed");

    vi.clearAllMocks();
    notifyOnEvent(env("a", finished({ kind: "cancelled" })), state(["a", {}]));
    nothingShown();
  });

  it("calls a thread done when it goes idle after working, and offers to move it to Done", () => {
    notifyOnEvent(env("a", idle), state(["a", { status: "working" }]));
    const t = shown("success");
    expect(t).toMatchObject({ headline: "Task a is done", cancel: { label: "Move to Done" } });
    t.cancel!.onClick();
    expect(mocks.archiveThread).toHaveBeenCalledWith("a", true);
  });

  it("offers Move to Done only for threads and forks not already there", () => {
    notifyOnEvent(env("f", idle), state(["f", { kind: "fork", status: "thinking" }]));
    expect(shown("success").cancel?.label).toBe("Move to Done");

    vi.clearAllMocks();
    notifyOnEvent(env("a", idle), state(["a", { status: "waiting", archived: true }]));
    expect(shown("success").cancel).toBeUndefined();
  });

  it("doesn't announce subagents finishing, only their failures", () => {
    notifyOnEvent(env("s", idle), state(["s", { kind: "subagent", status: "working" }]));
    notifyOnEvent(env("s", { type: "finished", outcome: { kind: "done", summary: "ok" } } as AgentEvent), state(["s", { kind: "subagent", status: "working" }]));
    nothingShown();
    notifyOnEvent(env("s", { type: "finished", outcome: { kind: "failed", error: "boom" } } as AgentEvent), state(["s", { kind: "subagent", status: "working" }]));
    expect(shown("error").headline).toBeDefined();
  });

  it("stays quiet when an idle agent is reported idle again, or starts working", () => {
    notifyOnEvent(env("a", idle), state(["a", { status: "idle" }]));
    notifyOnEvent(env("a", idle), state(["a", { status: "done" }]));
    notifyOnEvent(env("a", { type: "status", status: "working", activity: null } as AgentEvent), state(["a", { status: "idle" }]));
    nothingShown();
  });

  it("reports a context agent's document with what it read, linking to the project", () => {
    mocks.filesRead = 3;
    notifyOnEvent(env("c", finished({ kind: "done", summary: "" })), state(["c", { kind: "context" }]));
    const t = shown("success");
    expect(t).toMatchObject({ headline: "Project context ready", description: "3 files read", action: { label: "View" } });
    t.action.onClick();
    expect(mocks.openProjectOverview).toHaveBeenCalledWith("proj-c");
  });

  it("says a context update was updated, and leaves out a count of nothing", () => {
    notifyOnEvent(env("c", idle), state(["c", { kind: "context", updatesContext: true }]));
    expect(shown("success")).toMatchObject({ headline: "Project context updated", description: undefined, cancel: undefined });
  });

  it("reports a failed context agent like any other", () => {
    notifyOnEvent(env("c", finished({ kind: "failed", error: "x" })), state(["c", { kind: "context" }]));
    expect(shown("error").headline).toBe("Task c failed");
  });
});

describe("native notifications", () => {
  const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

  it("are sent only while the window is in the background", async () => {
    native.isPermissionGranted.mockResolvedValue(true);
    notifyOnEvent(env("a", permission("Edit files")), state(["a", {}]));
    await flush();
    expect(native.sendNotification).not.toHaveBeenCalled();

    focused = false;
    notifyOnEvent(env("a", permission("Edit files")), state(["a", {}]));
    await flush();
    expect(native.sendNotification).toHaveBeenCalledWith({ title: "Task a needs you", body: "Edit files" });
  });

  it("respect the setting", async () => {
    focused = false;
    mocks.nativeEnabled.mockReturnValue(false);
    native.isPermissionGranted.mockResolvedValue(true);
    notifyOnEvent(env("a", permission("Edit files")), state(["a", {}]));
    await flush();
    expect(native.sendNotification).not.toHaveBeenCalled();
  });

  it("ask for permission once needed, and send nothing if refused", async () => {
    focused = false;
    native.isPermissionGranted.mockResolvedValue(false);
    native.requestPermission.mockResolvedValueOnce("granted").mockResolvedValueOnce("denied");
    notifyOnEvent(env("a", permission("one")), state(["a", {}]));
    await flush();
    notifyOnEvent(env("a", permission("two")), state(["a", {}]));
    await flush();
    expect(native.requestPermission).toHaveBeenCalledTimes(2);
    expect(native.sendNotification.mock.calls.map(([n]) => n.body)).toEqual(["one"]);
  });

  it("never throw: the toast already showed", async () => {
    focused = false;
    native.isPermissionGranted.mockRejectedValue(new Error("no plugin"));
    expect(() => notifyOnEvent(env("a", permission("x")), state(["a", {}]))).not.toThrow();
    await flush();
    expect(toast.warning).toHaveBeenCalledOnce();
  });
});

describe("automatic archiving", () => {
  it("covers each sweep with one toast, once it settles", () => {
    vi.useFakeTimers();
    const before = state(["a", {}], ["b", {}]);
    notifyOnEvent(env("a", archived(true)), before);
    vi.advanceTimersByTime(1000);
    notifyOnEvent(env("b", archived(true)), before);
    vi.advanceTimersByTime(1000);
    expect(toast).not.toHaveBeenCalled();
    vi.advanceTimersByTime(500);
    expect(toast).toHaveBeenCalledOnce();
    expect(toast.mock.calls[0][0]).toBe("Moved 2 idle threads to Done");

    // Show opens Done in the project of the last thread archived.
    (toast.mock.calls[0][1] as { action: { onClick: () => void } }).action.onClick();
    expect(mocks.setSectionOpen).toHaveBeenCalledWith(true);
    expect(mocks.openProject).toHaveBeenCalledWith("proj-b");
    expect(mocks.openPanel).toHaveBeenCalledWith({ kind: "threads" });
  });

  it("starts a fresh count for the next sweep", () => {
    vi.useFakeTimers();
    notifyOnEvent(env("a", archived(true)), state(["a", {}]));
    vi.advanceTimersByTime(1500);
    notifyOnEvent(env("a", archived(true)), state(["a", {}]));
    vi.advanceTimersByTime(1500);
    expect(toast.mock.calls.map(([text]) => text)).toEqual(["Moved 1 idle thread to Done", "Moved 1 idle thread to Done"]);
  });

  it("ignores archiving by the user and reopening", () => {
    vi.useFakeTimers();
    notifyOnEvent(env("a", archived(false)), state(["a", {}]));
    notifyOnEvent(env("a", archived(true, false)), state(["a", {}]));
    vi.advanceTimersByTime(5000);
    nothingShown();
  });
});
