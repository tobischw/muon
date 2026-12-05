// @vitest-environment jsdom
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { applyEvent } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { DockShownContext } from "@/features/workspace/dock-shown";
import { FIXTURE_AGENT, nextDelta, streamingThread } from "./transcript-fixture";
import { useShownAgent } from "./use-shown-agent";

describe("useShownAgent", () => {
  it("stops following the agent while its dock is hidden, and catches up when shown", () => {
    useAgents.setState(streamingThread(1));
    let shown = true;
    let renders = 0;
    const wrapper = ({ children }: { children: ReactNode }) => <DockShownContext value={shown}>{children}</DockShownContext>;
    const { result, rerender } = renderHook(() => (renders++, useShownAgent(FIXTURE_AGENT)), { wrapper });
    const stream = () => act(() => useAgents.setState((s) => applyEvent(s, nextDelta(s))));

    stream();
    expect(result.current).toBe(useAgents.getState().agents[FIXTURE_AGENT]);

    shown = false;
    rerender();
    const hiddenAt = renders;
    const stale = result.current;
    stream();
    stream();
    expect(renders).toBe(hiddenAt);
    expect(result.current).toBe(stale);

    shown = true;
    rerender();
    expect(result.current).toBe(useAgents.getState().agents[FIXTURE_AGENT]);
  });
});
