// @vitest-environment jsdom
// A pop-out window's page: one tab of its own, and everything else asked of the main window.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DockviewApi } from "dockview-react";
import type { AgentState } from "@/store/agents";

const closeWindow = vi.hoisted(() => vi.fn(() => Promise.resolve()));
const askMainWindow = vi.hoisted(() => vi.fn());
const placePanel = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ close: closeWindow, setTitle: () => Promise.resolve() }) }));
vi.mock("./requests", () => ({ askMainWindow }));
// This page is a pop-out's.
vi.mock("./window-mode", async (original) => {
  const mode = await original<typeof import("./window-mode")>();
  const popout = { kind: "popout", id: "w1" } as const;
  return { ...mode, isMainWindow: () => false, mainWindowStorage: () => mode.mainWindowStorage(popout) };
});
vi.mock("@/features/workspace/placement", async (original) => ({
  ...(await original<typeof import("@/features/workspace/placement")>()),
  placePanel,
}));

const { useAgents } = await import("@/store/agents-store");
const { registerDock, unregisterDock } = await import("@/features/workspace/dock-registry");
const { openAgent } = await import("@/features/workspace/open");
const { openBrowser } = await import("@/features/browser/open");
const { useTabs } = await import("@/features/workspace/tabs-store");
const { usePopouts } = await import("./popouts-store");
const { enterPopout, moveBackToMain, moveToMain, panelsToMove } = await import("./popout-window");

const TAB = "popout:w1";
const agentPanel = { kind: "agent", agentId: "a", preview: false } as const;
const agent = (id: string, projectId: string) => ({ info: { id, rootId: id, projectId, title: id.toUpperCase() } }) as unknown as AgentState;

interface FakePanel {
  id: string;
  params: unknown;
  api: { title: string; close: () => void };
}

/** A mounted dock with these panels, `front` in front. */
function mount(tabId: string, params: unknown[], front = 0): DockviewApi {
  const panels: FakePanel[] = [];
  params.forEach((p, i) => {
    const panel: FakePanel = { id: `p${i}`, params: p, api: { title: `Title ${i}`, close: () => void panels.splice(panels.indexOf(panel), 1) } };
    panels.push(panel);
  });
  const api = {
    panels,
    get activePanel() {
      return panels[front];
    },
    getPanel: (id: string) => panels.find((p) => p.id === id),
  } as unknown as DockviewApi;
  registerDock(tabId, api);
  return api;
}

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  useAgents.setState({ agents: { a: agent("a", "p"), b: agent("b", "p") } });
  usePopouts.setState({ popouts: [{ id: "w1", projectId: "p", panel: agentPanel, title: "A" }] });
  enterPopout("w1");
});

afterEach(() => unregisterDock(TAB));

describe("entering a pop-out", () => {
  it("holds its one tab, on the agent it shows", () => {
    const { tabs, activeTabId, activeAgent } = useTabs.getState();
    expect(tabs).toEqual([{ id: TAB, kind: "detached", projectId: "p", panel: agentPanel, title: "A" }]);
    expect(activeTabId).toBe(TAB);
    expect(activeAgent).toEqual({ [TAB]: "a" });
  });

  it("never saves over the main window's tabs", () => {
    localStorage.setItem("muon.tabs", "main's");
    useTabs.getState().setActiveAgent(TAB, "b");
    expect(localStorage.getItem("muon.tabs")).toBe("main's");
  });

  it("closes a window the main window no longer knows", () => {
    enterPopout("forgotten");
    expect(closeWindow).toHaveBeenCalledOnce();
  });
});

describe("its top-level tab actions", () => {
  it("open other tabs in the main window, leaving this one in front", () => {
    const tabs = useTabs.getState();
    tabs.openProject("q");
    tabs.openSettings();
    tabs.openExtensions();
    tabs.showStart();
    tabs.detach("p", { kind: "threads", preview: false }, "Threads");
    expect(askMainWindow.mock.calls.map(([request]) => request)).toEqual([
      { type: "openProject", projectId: "q" },
      { type: "openSettings" },
      { type: "openExtensions" },
      { type: "showStart" },
      { type: "detach", projectId: "p", panel: { kind: "threads", preview: false }, title: "Threads" },
    ]);
    expect(useTabs.getState().tabs.map((t) => t.id)).toEqual([TAB]);
    expect(useTabs.getState().activeTabId).toBe(TAB);
  });

  it("close the window when its tab closes (⌘W)", () => {
    useTabs.getState().close("project:p");
    expect(closeWindow).not.toHaveBeenCalled();
    useTabs.getState().close(TAB);
    expect(closeWindow).toHaveBeenCalledOnce();
  });

  it("close the window once its project is gone", () => {
    useTabs.getState().reconcile(["p", "q"]);
    expect(closeWindow).not.toHaveBeenCalled();
    useTabs.getState().reconcile(["q"]);
    expect(closeWindow).toHaveBeenCalledOnce();
  });
});

describe("opening things from a pop-out", () => {
  it("focuses an agent this window shows", () => {
    const dock = mount(TAB, [agentPanel]);
    openAgent("a");
    expect(placePanel).toHaveBeenCalledWith(dock, { kind: "agent", agentId: "a" }, expect.anything());
    expect(askMainWindow).not.toHaveBeenCalled();
  });

  it("asks the main window for any other agent", () => {
    mount(TAB, [agentPanel]);
    openAgent("b", { keep: true });
    expect(placePanel).not.toHaveBeenCalled();
    expect(askMainWindow).toHaveBeenCalledWith({ type: "openAgent", agentId: "b", keep: true });
  });

  it("opens web pages in the main window", () => {
    openBrowser("https://example.com/");
    expect(askMainWindow).toHaveBeenCalledWith({ type: "openBrowser", url: "https://example.com/" });
  });
});

describe("moving back", () => {
  const file = { kind: "file", agentId: "a", path: "src/x.ts", preview: true };

  it("moves every panel to the main window, the one in front last, kept open, and closes", () => {
    mount(TAB, [agentPanel, file], 0);
    moveBackToMain();
    expect(askMainWindow).toHaveBeenCalledWith({
      type: "takePanels",
      projectId: "p",
      panels: [
        { params: { ...file, preview: false }, title: "Title 1" },
        { params: agentPanel, title: "Title 0" },
      ],
    });
    expect(closeWindow).toHaveBeenCalledOnce();
  });

  it("moves one panel, closing the window once nothing's left", () => {
    const dock = mount(TAB, [agentPanel, file], 0);
    moveToMain("p1");
    expect(askMainWindow).toHaveBeenLastCalledWith({ type: "takePanels", projectId: "p", panels: [{ params: { ...file, preview: false }, title: "Title 1" }] });
    expect(dock.panels).toHaveLength(1);
    expect(closeWindow).not.toHaveBeenCalled();
    moveToMain("p0");
    expect(closeWindow).toHaveBeenCalledOnce();
  });

  it("skips what isn't a panel of Muon's", () => {
    const dock = mount(TAB, [{ unknown: true }, agentPanel], 1);
    expect(panelsToMove(dock)).toEqual([{ params: agentPanel, title: "Title 1" }]);
  });
});
