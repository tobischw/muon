// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DockviewApi } from "dockview-react";
import type { AgentState } from "@/store/agents";
import type { MenuItem } from "@/lib/menu";

const api = vi.hoisted(() => ({ discardFileChanges: vi.fn() }));
const open = vi.hoisted(() => ({ openAgent: vi.fn(), openNewThread: vi.fn(), openPanel: vi.fn() }));
const toast = vi.hoisted(() => Object.assign(vi.fn(), { error: vi.fn() }));
vi.mock("@/lib/api", () => ({ api }));
vi.mock("@/features/workspace/open", () => open);
vi.mock("sonner", () => ({ toast }));

const { useAgents } = await import("@/store/agents-store");
const { useFocus } = await import("@/store/focus");
const { registerDock, unregisterDock } = await import("@/features/workspace/dock-registry");
const { useTabs } = await import("@/features/workspace/tabs-store");
const { chatAboutFile, discardFile, dismissDiscardFile, frontFile, openFileChanges, requestDiscardFile, showFileChanges, useDiscardRequest } =
  await import("./actions");
const { discardItem, fileChatItems } = await import("./menu");
const { useFocusDrafts } = await import("./store");

const agent = (id: string, rootId: string, transcript: unknown[] = []) =>
  ({ info: { id, rootId, projectId: "p" }, transcript }) as unknown as AgentState;

const items = (group: readonly (MenuItem | false | null | undefined)[]) => group.filter((i): i is MenuItem => !!i);

beforeEach(() => {
  vi.clearAllMocks();
  useFocusDrafts.setState({ files: {} });
  useDiscardRequest.setState({ request: null });
  useFocus.setState({ input: null });
  useAgents.setState({
    agents: {
      root: agent("root", "root", [{ kind: "focus", path: "src/about.ts" }]),
      sub: agent("sub", "root"),
    },
  });
});

describe("useFocusDrafts", () => {
  it("keeps one file per composer and clears it with null", () => {
    const { set } = useFocusDrafts.getState();
    set("a", "x.ts");
    set("b", "y.ts");
    set("a", "z.ts");
    expect(useFocusDrafts.getState().files).toEqual({ a: "z.ts", b: "y.ts" });
    set("a", null);
    set("missing", null);
    expect(useFocusDrafts.getState().files).toEqual({ b: "y.ts" });
  });
});

describe("chatAboutFile", () => {
  it("starts a new thread in the agent's project with the file as its subject", () => {
    chatAboutFile("sub", "src/a.ts", "newThread");
    expect(useFocusDrafts.getState().files).toEqual({ "new:p": "src/a.ts" });
    expect(open.openNewThread).toHaveBeenCalledOnce();
    expect(open.openAgent).not.toHaveBeenCalled();
  });

  it("asks a subagent's file of its thread, not the subagent", () => {
    chatAboutFile("sub", "src/a.ts", "thread");
    expect(useFocusDrafts.getState().files).toEqual({ root: "src/a.ts" });
    expect(open.openAgent).toHaveBeenCalledWith("root", { keep: true });
    expect(useFocus.getState().input?.target).toBe("composer");
  });

  it("does nothing for an unknown agent", () => {
    chatAboutFile("gone", "src/a.ts", "thread");
    chatAboutFile("gone", "src/a.ts", "newThread");
    expect(useFocusDrafts.getState().files).toEqual({});
    expect(open.openAgent).not.toHaveBeenCalled();
    expect(open.openNewThread).not.toHaveBeenCalled();
  });
});

describe("frontFile", () => {
  const dock = (params: unknown) => ({ activePanel: params === undefined ? undefined : { params } }) as unknown as DockviewApi;

  it("is the file in front of the dock on screen, else null", () => {
    registerDock("hidden", dock({ kind: "file", agentId: "root", path: "src/b.ts", preview: true }));
    useTabs.setState({ activeTabId: "t" });
    registerDock("t", dock({ kind: "file", agentId: "root", path: "src/a.ts", preview: true }));
    expect(frontFile()).toEqual({ agentId: "root", path: "src/a.ts" });
    registerDock("t", dock({ kind: "diff", agentId: "root", path: "src/a.ts", preview: true }));
    expect(frontFile()).toBeNull();
    registerDock("t", dock({ kind: "not-a-panel", path: "x" }));
    expect(frontFile()).toBeNull();
    registerDock("t", dock(undefined));
    expect(frontFile()).toBeNull();
    unregisterDock("t");
    expect(frontFile()).toBeNull();
    unregisterDock("hidden");
  });
});

describe("file changes", () => {
  it("opens the file's changes view, beside when a conversation just started", () => {
    openFileChanges("root", "src/a.ts");
    expect(open.openPanel).toHaveBeenLastCalledWith({ kind: "file", agentId: "root", path: "src/a.ts", view: "changes" }, {});
    showFileChanges("root", "src/a.ts");
    expect(open.openPanel).toHaveBeenLastCalledWith({ kind: "file", agentId: "root", path: "src/a.ts", view: "changes" }, { beside: true });
  });
});

describe("discarding", () => {
  it("asks first, and forgets the request when dismissed", () => {
    requestDiscardFile("root", "src/a.ts");
    expect(useDiscardRequest.getState().request).toEqual({ agentId: "root", path: "src/a.ts" });
    dismissDiscardFile();
    expect(useDiscardRequest.getState().request).toBeNull();
  });

  it("resolves to whether the engine discarded, and says why it couldn't", async () => {
    api.discardFileChanges.mockResolvedValueOnce(undefined);
    expect(await discardFile("root", "src/a.ts")).toBe(true);
    expect(api.discardFileChanges).toHaveBeenCalledWith("root", "src/a.ts");

    api.discardFileChanges.mockRejectedValueOnce("not in a worktree");
    expect(await discardFile("root", "src/a.ts")).toBe(false);
    expect(toast.error).toHaveBeenCalledWith("Couldn't discard the changes", { description: "not in a worktree" });
  });
});

describe("menu", () => {
  it("offers a new thread or the file's own thread", () => {
    const [newThread, thread] = items(fileChatItems("sub", "src/a.ts"));
    newThread.onSelect!();
    thread.onSelect!();
    expect(open.openNewThread).toHaveBeenCalledOnce();
    expect(open.openAgent).toHaveBeenCalledWith("root", { keep: true });
  });

  it("offers Discard for a changed file, or one the thread is about", () => {
    expect(items(discardItem("root", "src/a.ts", true))).toHaveLength(1);
    expect(items(discardItem("root", "src/a.ts", false))).toHaveLength(0);
    // The focus is recorded on the thread, so a subagent's menu finds it there.
    expect(items(discardItem("sub", "src/about.ts", false))).toHaveLength(1);
    expect(items(discardItem("gone", "src/about.ts", false))).toHaveLength(0);
  });

  it("requests the discard rather than doing it", () => {
    const [discard] = items(discardItem("sub", "src/a.ts", true));
    expect(discard.destructive).toBe(true);
    discard.onSelect!();
    expect(useDiscardRequest.getState().request).toEqual({ agentId: "sub", path: "src/a.ts" });
    expect(api.discardFileChanges).not.toHaveBeenCalled();
  });
});
