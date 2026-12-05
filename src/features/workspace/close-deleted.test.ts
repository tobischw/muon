// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { followDeletedAgents, isGone } from "./close-deleted";
import { useTabs } from "./tabs-store";

// Only presence, thread and Done state matter here.
const agent = (id: string, rootId = id, archived = false) => ({ info: { id, rootId }, archived }) as AgentState;

describe("closing what a deleted agent leaves behind", () => {
  let stop: () => void;

  beforeEach(() => {
    useAgents.setState({ agents: { a: agent("a"), b: agent("b") }, lastSeq: 5 });
    useTabs.setState({ tabs: [], activeTabId: null, activeAgent: {} });
    stop = followDeletedAgents();
  });
  afterEach(() => stop());

  it("closes moved-out tabs of deleted agents and forgets them as a tab's selection", () => {
    const tabs = useTabs.getState();
    tabs.detach("p", { kind: "agent", agentId: "a", preview: false }, "A");
    tabs.detach("p", { kind: "agent", agentId: "b", preview: false }, "B");
    tabs.setActiveAgent("project:p", "a");

    useAgents.setState({ agents: { b: agent("b") } });

    expect(useTabs.getState().tabs.map((t) => t.kind === "detached" && t.panel)).toEqual([
      { kind: "agent", agentId: "b", preview: false },
    ]);
    expect(useTabs.getState().activeAgent).toEqual({});
  });

  it("closes a thread's tabs, and its subagents', when it moves to Done", () => {
    useAgents.setState({ agents: { a: agent("a"), s: agent("s", "a"), b: agent("b") } });
    const tabs = useTabs.getState();
    tabs.detach("p", { kind: "agent", agentId: "s", preview: false }, "Sub");
    tabs.detach("p", { kind: "agent", agentId: "b", preview: false }, "B");

    useAgents.setState({ agents: { a: agent("a", "a", true), s: agent("s", "a"), b: agent("b") } });

    expect(useTabs.getState().tabs.map((t) => t.kind === "detached" && t.panel.kind === "agent" && t.panel.agentId)).toEqual(["b"]);
  });

  it("drops saved panels of deleted agents only once agents are loaded", () => {
    expect(isGone({ kind: "agent", agentId: "zzz", preview: false })).toBe(true);
    expect(isGone({ kind: "agent", agentId: "a", preview: false })).toBe(false);
    expect(isGone({ kind: "threads" })).toBe(false);
    useAgents.setState({ agents: {}, lastSeq: 0 });
    expect(isGone({ kind: "agent", agentId: "zzz", preview: false })).toBe(false);
  });
});
