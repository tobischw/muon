// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DockviewApi } from "dockview-react";
import type { AgentState } from "@/store/agents";

const toast = vi.hoisted(() => vi.fn());
const placePanel = vi.hoisted(() => vi.fn());
const applyProjectLayout = vi.hoisted(() => vi.fn());
const revealView = vi.hoisted(() => vi.fn());
const activityBar = vi.hoisted(() => ({ on: false }));
vi.mock("sonner", () => ({ toast }));
vi.mock("./default-layout", () => ({ applyProjectLayout }));
vi.mock("./sidebar/setting", () => ({ activityBarOn: () => activityBar.on }));
// What the sidebar does with a view is sidebar-group's job; here only that it gets the view.
vi.mock("./sidebar/sidebar-group", () => ({ revealView, toggleSidebar: vi.fn() }));
// Where a panel lands is placement.test.ts's job; here only which dock it goes to matters.
vi.mock("./placement", async (original) => ({ ...(await original<typeof import("./placement")>()), placePanel }));

const { useAgents } = await import("@/store/agents-store");
const { useFocus } = await import("@/store/focus");
const { registerDock, unregisterDock } = await import("./dock-registry");
const { saveLayout } = await import("./layout-storage");
const { projectTabId, useTabs } = await import("./tabs-store");
const open = await import("./open");

const agent = (id: string, projectId: string, rootId = id, title = id.toUpperCase()) =>
  ({ info: { id, rootId, projectId, title } }) as unknown as AgentState;

/** A mounted dock showing panels with these params. */
function mount(tabId: string, params: unknown[] = []) {
  const panels = params.map((p, i) => ({ id: `p${i}`, params: p, api: { title: `Title ${i}`, close: vi.fn() } }));
  const api = { panels, getPanel: (id: string) => panels.find((p) => p.id === id) } as unknown as DockviewApi;
  registerDock(tabId, api);
  return { api, panels };
}

const P = projectTabId("p");
const Q = projectTabId("q");

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  useTabs.setState({ tabs: [], activeTabId: null, activeAgent: {}, activePath: {} });
  useAgents.setState({ agents: { a: agent("a", "p"), sub: agent("sub", "p", "a"), b: agent("b", "q") } });
  useFocus.setState({ input: null, transcriptItem: null });
});

afterEach(() => {
  // Mounting runs (and so drops) work a test left queued for a tab that never mounted.
  for (const id of [P, Q, "settings"]) {
    registerDock(id, { panels: [] } as unknown as DockviewApi);
    unregisterDock(id);
  }
});

describe("openPanel", () => {
  it("does nothing on the start screen", () => {
    open.openPanel({ kind: "threads" });
    expect(placePanel).not.toHaveBeenCalled();
  });

  it("places it in the active tab's dock and records the focused agent", () => {
    useTabs.getState().openProject("p");
    const { api } = mount(P);
    open.openPanel({ kind: "agent", agentId: "a" }, { keep: true });
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "agent", agentId: "a" }, { keep: true });
    expect(useTabs.getState().activeAgent).toEqual({ [P]: "a" });
  });

  it("waits for the active tab's dock to mount", () => {
    useTabs.getState().openProject("p");
    open.openPanel({ kind: "threads" });
    expect(placePanel).not.toHaveBeenCalled();
    const { api } = mount(P);
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "threads" }, undefined);
  });
});

describe("openAgent", () => {
  it("ignores agents that don't exist", () => {
    open.openAgent("gone");
    expect(useTabs.getState().tabs).toEqual([]);
  });

  it("opens the agent's project tab and titles the panel after it", () => {
    open.openAgent("b", { keep: true });
    expect(useTabs.getState().activeTabId).toBe(Q);
    const { api } = mount(Q);
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "agent", agentId: "b" }, { keep: true, beside: undefined, title: "B" });
    expect(useTabs.getState().activeAgent[Q]).toBe("b");
  });

  it("stays in the mounted tab when it already shows the agent", () => {
    const detached = useTabs.getState().detach("p", { kind: "agent", agentId: "b", preview: false }, "B");
    const { api } = mount(detached, [{ kind: "agent", agentId: "b", preview: false }]);
    open.openAgent("b");
    expect(useTabs.getState().activeTabId).toBe(detached);
    expect(useTabs.getState().tabs.map((t) => t.id)).toEqual([detached]);
    expect(placePanel).toHaveBeenCalledWith(api, expect.anything(), expect.anything());
    unregisterDock(detached);
  });

  it("switches to another tab whose saved layout shows the agent", () => {
    useTabs.getState().openProject("p");
    const other = useTabs.getState().detach("q", { kind: "agent", agentId: "b", preview: false }, "B");
    saveLayout(other, { panels: { x: { id: "x", params: { kind: "agent", agentId: "b", preview: false } } } } as never);
    useTabs.getState().activate(P);
    mount(P);
    open.openAgent("b");
    expect(useTabs.getState().activeTabId).toBe(other);
  });

  it("opens in the mounted tab when it is the agent's project tab", () => {
    useTabs.getState().openProject("p");
    const { api } = mount(P);
    open.openAgent("sub", { beside: true });
    expect(useTabs.getState().activeTabId).toBe(P);
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "agent", agentId: "sub" }, { keep: undefined, beside: true, title: "SUB" });
  });

  it("scrolls the transcript to the item it was asked for", () => {
    open.openAgent("a", { itemKey: "turn-3" });
    expect(useFocus.getState().transcriptItem?.target).toEqual({ agentId: "a", key: "turn-3" });
  });
});

describe("files", () => {
  it("opens files of the focused agent's thread", () => {
    useTabs.getState().openProject("p");
    useTabs.getState().setActiveAgent(P, "sub");
    const { api } = mount(P);
    expect(open.activeThreadId()).toBe("a");
    open.openFile("src/x.ts", { target: { line: 4 } });
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "file", agentId: "a", path: "src/x.ts", target: { line: 4 } }, { keep: undefined });
  });

  it("says why without a thread", () => {
    useTabs.getState().openProject("p");
    mount(P);
    expect(open.activeThreadId()).toBeNull();
    open.openFile("src/x.ts");
    expect(toast).toHaveBeenCalledOnce();
    expect(placePanel).not.toHaveBeenCalled();
  });

  it("has no thread once the focused agent is gone", () => {
    useTabs.getState().openProject("p");
    useTabs.getState().setActiveAgent(P, "deleted");
    expect(open.activeThreadId()).toBeNull();
  });
});

describe("openNewThread", () => {
  it("moves from Settings to a project tab first", () => {
    useTabs.getState().openProject("q");
    useTabs.getState().openProject("p");
    useTabs.getState().openSettings();
    open.openNewThread();
    expect(useTabs.getState().activeTabId).toBe(Q);
    const { api } = mount(Q);
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "newThread" }, { keep: true });
    expect(useFocus.getState().input?.target).toBe("composer");
  });

  it("falls back to the start screen without a project tab", () => {
    useTabs.getState().openSettings();
    open.openNewThread();
    expect(useTabs.getState().activeTabId).toBeNull();
    expect(useFocus.getState().input?.target).toBe("composer");
  });

  it("stays in a detached tab, which belongs to a project", () => {
    const detached = useTabs.getState().detach("p", { kind: "threads", preview: false }, "Threads");
    open.openNewThread();
    expect(useTabs.getState().activeTabId).toBe(detached);
  });
});

describe("openNewProject", () => {
  it("uses the new-thread panel's project mode in a project tab", () => {
    useTabs.getState().openProject("p");
    const { api } = mount(P);
    open.openNewProject();
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "newThread", newProject: true }, { keep: true });
  });

  it("uses the start screen anywhere else", () => {
    useTabs.getState().openSettings();
    open.openNewProject();
    expect(useTabs.getState().activeTabId).toBeNull();
    expect(placePanel).not.toHaveBeenCalled();
  });
});

describe("openProjectThread", () => {
  it("opens the project's tab on the thread before its events arrive", () => {
    open.openProjectThread("p", "fresh");
    expect(useTabs.getState().activeTabId).toBe(P);
    expect(useTabs.getState().activeAgent[P]).toBe("fresh");
    const { api } = mount(P);
    expect(placePanel).toHaveBeenCalledWith(api, { kind: "agent", agentId: "fresh" }, { keep: true });
  });
});

describe("resetLayout", () => {
  it("restores a project tab's default layout around its focused agent", () => {
    useTabs.getState().openProject("p");
    useTabs.getState().setActiveAgent(P, "a");
    const { api } = mount(P);
    open.resetLayout();
    expect(applyProjectLayout).toHaveBeenCalledWith(api, "a");
  });

  it("leaves other tabs alone", () => {
    const detached = useTabs.getState().detach("p", { kind: "threads", preview: false }, "Threads");
    mount(detached);
    open.resetLayout();
    expect(applyProjectLayout).not.toHaveBeenCalled();
    unregisterDock(detached);
  });
});

describe("detaching", () => {
  it("moves a dock panel into a kept tab of its own", () => {
    useTabs.getState().openProject("p");
    const { panels } = mount(P, [{ kind: "file", agentId: "a", path: "x.ts", preview: true }]);
    open.detachDockPanel("p0");
    expect(panels[0].api.close).toHaveBeenCalled();
    const tab = useTabs.getState().tabs.at(-1);
    expect(tab).toMatchObject({ kind: "detached", projectId: "p", title: "Title 0", panel: { kind: "file", path: "x.ts", preview: false } });
    expect(useTabs.getState().activeTabId).toBe(tab?.id);
  });

  it("detaches nothing it can't place", () => {
    useTabs.getState().openSettings();
    const { panels } = mount("settings", [{ kind: "threads" }]);
    open.detachDockPanel("p0");
    open.detachDockPanel("missing");
    expect(panels[0].api.close).not.toHaveBeenCalled();
    expect(useTabs.getState().tabs.map((t) => t.kind)).toEqual(["settings"]);
  });

  it("detaches a dragged agent into its own project, and other panels into the active one", () => {
    useTabs.getState().openProject("p");
    open.detachSpec({ kind: "agent", agentId: "b" });
    expect(useTabs.getState().tabs.at(-1)).toMatchObject({ projectId: "q", title: "B", panel: { kind: "agent", agentId: "b", preview: false } });

    useTabs.getState().activate(P);
    open.detachSpec({ kind: "sourceControl" });
    expect(useTabs.getState().tabs.at(-1)).toMatchObject({ projectId: "p", title: "Source control" });

    const count = useTabs.getState().tabs.length;
    useTabs.getState().showStart();
    open.detachSpec({ kind: "sourceControl" });
    expect(useTabs.getState().tabs).toHaveLength(count);
  });
});

describe("focus shortcuts", () => {
  it("show their panel and focus its input", () => {
    useTabs.getState().openProject("p");
    mount(P);
    const cases = [
      [open.findFile, "fileTree", "fileFilter"],
      [open.searchCode, "search", "codeSearch"],
    ] as const;
    for (const [fn, kind, input] of cases) {
      fn();
      expect(placePanel).toHaveBeenLastCalledWith(expect.anything(), { kind }, undefined);
      expect(useFocus.getState().input?.target).toBe(input);
    }
  });

  it("show their view in the sidebar with the activity bar on", () => {
    activityBar.on = true;
    useTabs.getState().openProject("p");
    const { api } = mount(P);
    open.findFile();
    expect(revealView).toHaveBeenLastCalledWith(api, { kind: "fileTree" });
    expect(useFocus.getState().input?.target).toBe("fileFilter");
    activityBar.on = false;
  });
});
