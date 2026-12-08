// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import type { DockviewApi } from "dockview-react";
import { BOTTOM_GROUP_ID, SIDEBAR_GROUP_ID } from "./dock-groups";
import { rememberDraggedPlaces } from "./drag-places";
import { rememberedPlace, resetPanelPlaces } from "./panel-places";

type Listener<E> = (e: E) => void;

/** A dock that only announces tab drags and panel moves. */
function fakeDock() {
  const drags: Listener<{ panel: { id: string } }>[] = [];
  const moves: Listener<{ panel: unknown; to: unknown }>[] = [];
  const on = <E,>(list: Listener<E>[]) => (fn: Listener<E>) => {
    list.push(fn);
    return { dispose: () => list.splice(list.indexOf(fn), 1) };
  };
  const api = { onWillDragPanel: on(drags), onDidMovePanel: on(moves) } as unknown as DockviewApi;
  const group = (id: string) => ({ id, panels: [] });
  const shell = { id: "shell", params: { kind: "terminal", processId: "p", preview: false } };
  return {
    api,
    group,
    shell,
    drag: (panel: { id: string }) => drags.forEach((fn) => fn({ panel })),
    move: (panel: unknown, to: unknown) => moves.forEach((fn) => fn({ panel, to })),
  };
}

beforeEach(() => resetPanelPlaces());

describe("rememberDraggedPlaces", () => {
  it("remembers where the user drops a panel's tab", () => {
    const dock = fakeDock();
    rememberDraggedPlaces(dock.api);
    dock.drag(dock.shell);
    dock.move(dock.shell, dock.group(SIDEBAR_GROUP_ID));
    expect(rememberedPlace({ kind: "terminal" })).toBe("sidebar");
    // Dragged back home, the kind opens there by default again.
    dock.drag(dock.shell);
    dock.move(dock.shell, dock.group(BOTTOM_GROUP_ID));
    expect(rememberedPlace({ kind: "terminal" })).toBeUndefined();
  });

  it("ignores panels Muon moves itself, and drags that end without a drop", () => {
    const dock = fakeDock();
    const tracking = rememberDraggedPlaces(dock.api);
    dock.move(dock.shell, dock.group(SIDEBAR_GROUP_ID));
    dock.drag(dock.shell);
    window.dispatchEvent(new Event("dragend"));
    dock.move(dock.shell, dock.group(SIDEBAR_GROUP_ID));
    expect(rememberedPlace({ kind: "terminal" })).toBeUndefined();

    tracking.dispose();
    dock.drag(dock.shell);
    dock.move(dock.shell, dock.group(SIDEBAR_GROUP_ID));
    expect(rememberedPlace({ kind: "terminal" })).toBeUndefined();
  });
});
