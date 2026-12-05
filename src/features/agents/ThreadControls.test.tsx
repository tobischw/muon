// @vitest-environment jsdom
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { AgentTree } from "./AgentTree";
import { ThreadSearchSortBar } from "./ThreadControls";
import { useCollapsedFolders, useFolders } from "./folders-store";
import { useThreadSearch, useThreadSort } from "./thread-view-store";

vi.mock("@/lib/api", () => ({
  api: {
    folders: vi.fn().mockResolvedValue([]),
    autoGroupThreads: vi.fn().mockResolvedValue({ moved: 0, foldersCreated: 0 }),
  },
  onEngineEvent: vi.fn().mockResolvedValue(() => {}),
}));

vi.mock("@/features/workspace/tabs-store", () => ({
  useActiveProject: () => "p1",
  useSelectedAgentId: () => null,
}));

function info(id: string, title: string, projectId: string, createdAt: number): AgentInfo {
  return {
    id,
    parentId: null,
    rootId: id,
    projectId,
    kind: "thread",
    title,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt,
  };
}

function seed() {
  const events: [string, AgentEvent][] = [
    ["t1", { type: "spawned", agent: info("t1", "Sidebar polish", "p1", 100) }],
    ["t1", { type: "movedToFolder", folderId: "f1" }],
    ["t2", { type: "spawned", agent: info("t2", "Archived webhook fix", "p1", 200) }],
    ["t2", { type: "userMessage", turn: 1, text: "Debug Stripe webhook retry" }],
    ["t2", { type: "archived", archived: true, automatic: false }],
    ["t3", { type: "spawned", agent: info("t3", "Stripe billing docs", "p2", 300) }],
  ];
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i + 1, event }));
  const state = applyEvents(initialAgentsState, envs);
  useAgents.setState(state);
  useFolders.setState({
    byProject: { p1: [{ id: "f1", name: "UI", parentId: null, order: 0 }] },
    renaming: null,
    grouping: {},
  });
  useCollapsedFolders.setState({ collapsed: { f1: true } });
  useWorkspace.setState({
    projects: [
      { id: "p1", name: "Alpha", path: "/a", isGit: true },
      { id: "p2", name: "Beta", path: "/b", isGit: true },
    ],
  });
}

describe("ThreadSearchSortBar and AgentTree", () => {
  beforeEach(() => {
    // The row shows once opened from the header button.
    useThreadSearch.setState({ query: "", open: true });
    useThreadSort.setState({ sort: "newest" });
    seed();
  });

  it("filters across collapsed folders, Done threads, and other projects, and clears on Escape", () => {
    render(
      <>
        <ThreadSearchSortBar />
        <AgentTree />
      </>,
    );

    // Folder UI starts collapsed, so Sidebar polish is hidden until searched.
    expect(screen.queryByText("Sidebar polish")).toBeNull();

    const input = screen.getByLabelText("Search threads");
    fireEvent.change(input, { target: { value: "sidebar" } });
    expect(screen.getByText("Sidebar polish")).toBeTruthy();

    // Searching a term inside a Done thread's message and another project's title surfaces both.
    fireEvent.change(input, { target: { value: "stripe" } });
    expect(screen.getByText("Archived webhook fix")).toBeTruthy();
    expect(screen.getByText("Other projects")).toBeTruthy();
    expect(screen.getByText("Stripe billing docs")).toBeTruthy();
    expect(screen.getByText("Beta")).toBeTruthy();

    // Escape clears the query.
    fireEvent.keyDown(input, { key: "Escape" });
    expect(useThreadSearch.getState().query).toBe("");
    expect(screen.queryByText("Other projects")).toBeNull();
  });
});
