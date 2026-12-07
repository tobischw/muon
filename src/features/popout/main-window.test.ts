// @vitest-environment jsdom
// The main window's side of pop-outs: opening them, taking panels back, reopening them at launch.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DockviewApi } from "dockview-react";
import type { PopoutBounds } from "@/lib/api";
import type { AgentState } from "@/store/agents";
import type { MainWindowRequest } from "./requests";

const popoutOpen = vi.hoisted(() => vi.fn((..._args: unknown[]) => Promise.resolve()));
const popoutFocus = vi.hoisted(() => vi.fn((_id: string) => Promise.resolve(true)));
const placePanel = vi.hoisted(() => vi.fn());
const toastError = vi.hoisted(() => vi.fn());
const shown = vi.hoisted(() => ({ focused: 0 }));
const handlers = vi.hoisted(() => ({
  request: (_: MainWindowRequest) => {},
  closed: (_: string) => {},
  bounds: (_id: string, _bounds: PopoutBounds) => {},
}));
vi.mock("sonner", () => ({ toast: { error: toastError } }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    unminimize: () => Promise.resolve(),
    show: () => Promise.resolve(),
    setFocus: () => {
      shown.focused++;
      return Promise.resolve();
    },
  }),
}));
vi.mock("@/lib/api", async (original) => ({
  ...(await original<typeof import("@/lib/api")>()),
  api: { popoutOpen, popoutFocus },
  onPopoutClosed: async (handler: typeof handlers.closed) => ((handlers.closed = handler), () => {}),
  onPopoutBounds: async (handler: typeof handlers.bounds) => ((handlers.bounds = handler), () => {}),
}));
vi.mock("./requests", () => ({ onMainWindowRequest: async (handler: typeof handlers.request) => ((handlers.request = handler), () => {}) }));
vi.mock("@/features/workspace/placement", async (original) => ({
  ...(await original<typeof import("@/features/workspace/placement")>()),
  placePanel,
}));

const { useAgents } = await import("@/store/agents-store");
const { useWorkspace } = await import("@/store/workspace");
const { registerDock, unregisterDock } = await import("@/features/workspace/dock-registry");
const { loadLayout, saveLayout } = await import("@/features/workspace/layout-storage");
const { projectTabId, useTabs } = await import("@/features/workspace/tabs-store");
const { usePopouts } = await import("./popouts-store");
const { openAgent } = await import("@/features/workspace/open");
const { followPopouts, popOutDockPanel, popOutTab, restorePopouts } = await import("./main-window");

const P = projectTabId("p");
const agentPanel = { kind: "agent", agentId: "a", preview: false } as const;
const agent = (id: string, projectId: string) => ({ info: { id, rootId: id, projectId, title: `Thread ${id}` } }) as unknown as AgentState;
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A mounted dock with these panels; closing one removes it. */
function mount(tabId: string, params: unknown[]) {
  const panels: { id: string; params: unknown; api: { title: string; close: () => void } }[] = [];
  params.forEach((p, i) => {
    const panel = { id: `p${i}`, params: p, api: { title: `Title ${i}`, close: () => void panels.splice(panels.indexOf(panel), 1) } };
    panels.push(panel);
  });
  const api = { panels, getPanel: (id: string) => panels.find((p) => p.id === id), toJSON: () => ({ live: tabId }) } as unknown as DockviewApi;
  registerDock(tabId, api);
  return api;
}

const onlyPopout = () => {
  const [popout, ...rest] = usePopouts.getState().popouts;
  expect(rest).toEqual([]);
  return popout;
};

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  shown.focused = 0;
  usePopouts.setState({ popouts: [] });
  useTabs.setState({ tabs: [], activeTabId: null, activeAgent: {}, activePath: {} });
  useAgents.setState({ agents: { a: agent("a", "p") }, lastSeq: 1 });
  useWorkspace.setState({ projects: [{ id: "p" }, { id: "q" }] as never });
});

afterEach(() => {
  for (const id of [P, projectTabId("q")]) {
    registerDock(id, { panels: [] } as unknown as DockviewApi);
    unregisterDock(id);
  }
  useTabs.getState().tabs.forEach((t) => unregisterDock(t.id));
});

describe("opening a panel in a new window", () => {
  it("moves it out of the dock into a saved pop-out, titled by its thread", () => {
    useTabs.getState().openProject("p");
    const dock = mount(P, [agentPanel, { kind: "threads", preview: false }]);
    popOutDockPanel("p0");
    expect(dock.panels.map((p) => p.id)).toEqual(["p1"]);
    const popout = onlyPopout();
    expect(popout).toMatchObject({ projectId: "p", panel: agentPanel, title: "Thread a" });
    expect(popoutOpen).toHaveBeenCalledWith(popout.id, "Thread a", null);
  });

  it("keeps web pages in the main window", () => {
    useTabs.getState().openProject("p");
    const dock = mount(P, [{ kind: "browser", url: "https://example.com/", preview: false }]);
    popOutDockPanel("p0");
    expect(dock.panels).toHaveLength(1);
    expect(popoutOpen).not.toHaveBeenCalled();
  });

  it("takes a moved-out tab along, with its whole dock", () => {
    const tabId = useTabs.getState().detach("p", { kind: "threads", preview: false }, "Threads");
    mount(tabId, [{ kind: "threads", preview: false }]);
    popOutDockPanel("p0");
    const popout = onlyPopout();
    expect(useTabs.getState().tabs).toEqual([]);
    expect(loadLayout(`popout:${popout.id}`)).toEqual({ live: tabId });
    expect(popoutOpen).toHaveBeenCalledWith(popout.id, "Threads", null);
  });

  it("takes an unmounted moved-out tab's saved layout", () => {
    const tabId = useTabs.getState().detach("p", agentPanel, "Old title");
    useTabs.getState().openProject("p");
    saveLayout(tabId, { saved: true } as never);
    popOutTab(tabId);
    expect(loadLayout(`popout:${onlyPopout().id}`)).toEqual({ saved: true });
    expect(loadLayout(tabId)).toBeNull();
  });

  it("puts the panel back when the window can't open", async () => {
    popoutOpen.mockRejectedValueOnce(new Error("no"));
    useTabs.getState().openProject("p");
    const dock = mount(P, [agentPanel]);
    popOutDockPanel("p0");
    await settle();
    expect(usePopouts.getState().popouts).toEqual([]);
    expect(placePanel).toHaveBeenCalledWith(dock, agentPanel, { keep: true, title: "Thread a" });
    expect(toastError).toHaveBeenCalled();
  });
});

describe("following pop-outs", () => {
  let stop: () => void;
  beforeEach(async () => {
    usePopouts.getState().add({ id: "w1", projectId: "p", panel: agentPanel, title: "A" });
    saveLayout("popout:w1", { saved: true } as never);
    stop = await followPopouts();
  });
  afterEach(() => stop());

  it("forgets one once it's closed", () => {
    handlers.closed("w1");
    expect(usePopouts.getState().popouts).toEqual([]);
    expect(loadLayout("popout:w1")).toBeNull();
  });

  it("saves where one is once it stops moving", () => {
    vi.useFakeTimers();
    try {
      handlers.bounds("w1", { x: 1, y: 2, width: 500, height: 600 });
      handlers.bounds("w1", { x: 10, y: 20, width: 500, height: 600 });
      expect(onlyPopout().bounds).toBeUndefined();
      vi.runAllTimers();
      expect(onlyPopout().bounds).toEqual({ x: 10, y: 20, width: 500, height: 600 });
    } finally {
      vi.useRealTimers();
    }
  });

  it("takes panels back into their project's tab, the last one in front, and comes forward", async () => {
    const file = { kind: "file", agentId: "a", path: "src/x.ts", preview: false } as const;
    handlers.request({ type: "takePanels", projectId: "p", panels: [{ params: file, title: "x.ts" }, { params: agentPanel, title: "A" }] });
    expect(useTabs.getState().activeTabId).toBe(P);
    const dock = mount(P, []);
    expect(placePanel.mock.calls).toEqual([
      [dock, file, { keep: true, title: "x.ts" }],
      [dock, agentPanel, { keep: true, title: "A" }],
    ]);
    expect(useTabs.getState().activeAgent[P]).toBe("a");
    await settle();
    expect(shown.focused).toBe(1);
  });

  it("opens what a pop-out asks for", () => {
    handlers.request({ type: "openSettings" });
    expect(useTabs.getState().activeTabId).toBe("settings");
    handlers.request({ type: "openProject", projectId: "q" });
    expect(useTabs.getState().activeTabId).toBe(projectTabId("q"));
  });
});

describe("opening an agent a pop-out shows", () => {
  beforeEach(() => usePopouts.getState().add({ id: "w1", projectId: "p", panel: agentPanel, title: "A" }));

  it("brings that window forward, from a notification or the threads list", () => {
    useTabs.getState().openProject("p");
    const dock = mount(P, [{ kind: "threads", preview: false }]);
    openAgent("a");
    expect(popoutFocus).toHaveBeenCalledWith("w1");
    expect(placePanel).not.toHaveBeenCalled();
    expect(dock.panels).toHaveLength(1);
  });

  it("opens it here when that window turns out to be gone", async () => {
    popoutFocus.mockResolvedValueOnce(false);
    useTabs.getState().openProject("p");
    const dock = mount(P, [{ kind: "threads", preview: false }]);
    openAgent("a");
    await settle();
    expect(usePopouts.getState().popouts).toEqual([]);
    expect(placePanel).toHaveBeenCalledWith(dock, { kind: "agent", agentId: "a" }, expect.anything());
  });

  it("focuses it here when the dock on screen shows it too", () => {
    useTabs.getState().openProject("p");
    const dock = mount(P, [agentPanel]);
    openAgent("a");
    expect(popoutFocus).not.toHaveBeenCalled();
    expect(placePanel).toHaveBeenCalledWith(dock, { kind: "agent", agentId: "a" }, expect.anything());
  });
});

describe("at launch", () => {
  it("reopens the pop-outs open at quit where they were, and forgets those of removed projects", () => {
    const bounds = { x: 10, y: 20, width: 500, height: 600 };
    usePopouts.getState().add({ id: "w1", projectId: "p", panel: agentPanel, title: "Old", bounds });
    usePopouts.getState().add({ id: "w2", projectId: "removed", panel: agentPanel, title: "B" });
    restorePopouts();
    expect(popoutOpen.mock.calls).toEqual([["w1", "Thread a", bounds]]);
    expect(usePopouts.getState().popouts.map((p) => p.id)).toEqual(["w1"]);
  });
});
