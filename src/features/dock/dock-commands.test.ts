// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

const openAgent = vi.hoisted(() => vi.fn());
const openNewThread = vi.hoisted(() => vi.fn());
const openPreferences = vi.hoisted(() => vi.fn());
vi.mock("@/features/workspace/open", () => ({ openAgent, openNewThread }));
vi.mock("@/features/preferences", () => ({ openPreferences }));

const { useTabs, projectTabId } = await import("@/features/workspace/tabs-store");
const { useFocus } = await import("@/store/focus");
const { runDockCommand } = await import("./dock-commands");

beforeEach(() => {
  vi.clearAllMocks();
  useTabs.setState({ tabs: [], activeTabId: null });
});

describe("runDockCommand", () => {
  it("starts a new thread the way ⌘N does", () => {
    runDockCommand({ type: "newThread" });
    expect(openNewThread).toHaveBeenCalledOnce();
  });

  it("opens the start screen for a new project, ready to type", () => {
    useTabs.getState().openProject("p");
    runDockCommand({ type: "newProject" });
    expect(useTabs.getState().activeTabId).toBeNull();
    expect(useFocus.getState().input?.target).toBe("composer");
  });

  it("opens a thread", () => {
    runDockCommand({ type: "openThread", threadId: "t1" });
    expect(openAgent).toHaveBeenCalledWith("t1");
  });

  it("opens or focuses a project's tab", () => {
    runDockCommand({ type: "openProject", projectId: "p" });
    runDockCommand({ type: "openProject", projectId: "p" });
    const { tabs, activeTabId } = useTabs.getState();
    expect(tabs.map((t) => t.id)).toEqual([projectTabId("p")]);
    expect(activeTabId).toBe(projectTabId("p"));
  });

  it("opens settings", () => {
    runDockCommand({ type: "settings" });
    expect(openPreferences).toHaveBeenCalledOnce();
  });
});
