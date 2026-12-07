// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import type { PanelParams } from "@/features/workspace/panels";
import { canPopOut, popoutShowing, popoutTab, sortForLaunch, withBounds, withoutPopout, withPopout, type Popout } from "./popouts";
import { findPopout, usePopouts } from "./popouts-store";

const agentPanel: PanelParams = { kind: "agent", agentId: "a", preview: false };
const popout = (id: string, projectId = "p", panel: PanelParams = agentPanel): Popout => ({ id, projectId, panel, title: id.toUpperCase() });
const BOUNDS = { x: 100, y: 120, width: 760, height: 860 };

describe("the pop-out list", () => {
  it("adds, replaces and removes by id", () => {
    const list = withPopout(withPopout([], popout("a")), popout("b"));
    expect(list.map((p) => p.id)).toEqual(["a", "b"]);
    expect(withPopout(list, { ...popout("a"), title: "New" }).find((p) => p.id === "a")?.title).toBe("New");
    expect(withoutPopout(list, "a").map((p) => p.id)).toEqual(["b"]);
  });

  it("keeps where each window was", () => {
    const list = withBounds([popout("a"), popout("b")], "b", BOUNDS);
    expect(list[0].bounds).toBeUndefined();
    expect(list[1].bounds).toEqual(BOUNDS);
    // A window that was closed meanwhile stays closed.
    expect(withBounds(list, "gone", BOUNDS)).toEqual(list);
  });
});

describe("a pop-out window's tab", () => {
  it("is a detached tab on its panel, with an id of its own", () => {
    expect(popoutTab(popout("a"))).toEqual({ id: "popout:a", kind: "detached", projectId: "p", panel: agentPanel, title: "A" });
  });

  it("is found by the agent it opened on", () => {
    const list = [popout("w0", "p", { kind: "threads", preview: false }), popout("w1")];
    expect(popoutShowing(list, "a")?.id).toBe("w1");
    expect(popoutShowing(list, "b")).toBeUndefined();
  });

  it("can be any panel but a web page, which belongs to the main window", () => {
    expect(canPopOut(agentPanel)).toBe(true);
    expect(canPopOut({ kind: "file", agentId: "a", path: "src/x.ts", preview: false })).toBe(true);
    expect(canPopOut({ kind: "browser", url: "https://example.com/", preview: false })).toBe(false);
  });
});

describe("at launch", () => {
  it("reopens pop-outs and forgets those whose project or thread is gone", () => {
    const gone: PanelParams = { kind: "agent", agentId: "deleted", preview: false };
    const list = [popout("a"), popout("b", "removed"), popout("c", "p", gone), popout("d", "q", { kind: "threads", preview: false })];
    const { reopen, forget } = sortForLaunch(list, new Set(["p", "q"]), (panel) => panel === gone);
    expect(reopen.map((p) => p.id)).toEqual(["a", "d"]);
    expect(forget).toEqual(["b", "c"]);
  });
});

describe("the saved list", () => {
  beforeEach(() => {
    localStorage.clear();
    usePopouts.setState({ popouts: [] });
  });

  it("is saved, for the windows to read when they load and for the next launch", () => {
    usePopouts.getState().add(popout("a"));
    usePopouts.getState().setBounds("a", BOUNDS);
    expect(findPopout("a")).toEqual({ ...popout("a"), bounds: BOUNDS });
    expect(JSON.parse(localStorage.getItem("muon.popouts")!).state.popouts).toEqual([{ ...popout("a"), bounds: BOUNDS }]);
    usePopouts.getState().remove("a");
    expect(findPopout("a")).toBeUndefined();
  });
});
