// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { DockviewReact, type DockviewApi, type IDockviewPanelProps } from "dockview-react";
import { useCallback } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PanelVisibilityContext, type SubscribeVisibility, type VisibilityListener } from "@/lib/panel-visibility";
import { ScrollGlide } from "@/lib/scroll-glide";
import { clearScrollPositions } from "@/lib/scroll-position";
import { useStickToBottom } from "./use-stick-to-bottom";

interface BoxMetrics {
  clientHeight: number;
  scrollHeight: number;
  isConnected?: boolean;
}

let resizeCallbacks: ResizeObserverCallback[] = [];
let rafCallbacks: FrameRequestCallback[] = [];
let nowMs = 10_000;

function fireResize() {
  for (const cb of resizeCallbacks) cb([], {} as ResizeObserver);
}

function setMetrics(el: HTMLElement, { clientHeight, scrollHeight, isConnected }: BoxMetrics) {
  Object.defineProperty(el, "clientHeight", { configurable: true, value: clientHeight });
  Object.defineProperty(el, "scrollHeight", { configurable: true, value: scrollHeight });
  if (isConnected !== undefined) {
    Object.defineProperty(el, "isConnected", { configurable: true, value: isConnected });
  }
}

function userScroll(el: HTMLElement, top: number) {
  el.scrollTop = top;
  el.dispatchEvent(new Event("scroll"));
}

function Harness({ version, scope, metrics }: { version: number; scope?: string; metrics: BoxMetrics }) {
  const ref = useStickToBottom<HTMLDivElement>(version, scope);
  return (
    <div
      ref={(node) => {
        if (node) setMetrics(node, metrics);
        ref.current = node;
      }}
      data-testid="scroller"
    >
      <div />
    </div>
  );
}

function makeVisibilityController(): { subscribe: SubscribeVisibility; emit: (visible: boolean) => void } {
  const listeners = new Set<VisibilityListener>();
  return {
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    emit: (visible) => {
      for (const listener of listeners) listener(visible);
    },
  };
}

beforeEach(() => {
  clearScrollPositions();
  resizeCallbacks = [];
  rafCallbacks = [];
  nowMs = 10_000;
  vi.spyOn(performance, "now").mockImplementation(() => nowMs);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(cb: ResizeObserverCallback) {
        resizeCallbacks.push(cb);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    rafCallbacks.push(cb);
    return rafCallbacks.length;
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("useStickToBottom", () => {
  it("jumps straight to the bottom on first mount without gliding", () => {
    const { getByTestId } = render(<Harness version={1} scope="a1" metrics={{ clientHeight: 400, scrollHeight: 1400 }} />);
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(1000);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("glides smoothly when new content arrives while docked and visible", () => {
    const metrics = { clientHeight: 400, scrollHeight: 1400 };
    const { getByTestId, rerender } = render(<Harness version={1} scope="a1" metrics={metrics} />);
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(1000);

    // Move past the settle window and grow the content.
    nowMs += 3000;
    metrics.scrollHeight = 1600;
    rerender(<Harness version={2} scope="a1" metrics={metrics} />);
    expect(el.scrollTop).toBe(1000);
    expect(rafCallbacks.length).toBeGreaterThan(0);
  });

  it("snaps straight to the bottom on dock tab switch without gliding", () => {
    const visibility = makeVisibilityController();
    const metrics: BoxMetrics = { clientHeight: 400, scrollHeight: 1400, isConnected: true };
    const { getByTestId, rerender } = render(
      <PanelVisibilityContext.Provider value={visibility.subscribe}>
        <Harness version={1} scope="a1" metrics={metrics} />
      </PanelVisibilityContext.Provider>,
    );
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(1000);

    // Move past the initial settle window.
    nowMs += 5000;

    // Switch away: dockview detaches the DOM node and resets scrollTop to 0.
    setMetrics(el, { clientHeight: 0, scrollHeight: 0, isConnected: false });
    el.scrollTop = 0;
    visibility.emit(false);
    fireResize();

    // New content arrives while hidden; must not start a glide.
    rerender(
      <PanelVisibilityContext.Provider value={visibility.subscribe}>
        <Harness version={2} scope="a1" metrics={{ clientHeight: 0, scrollHeight: 0, isConnected: false }} />
      </PanelVisibilityContext.Provider>,
    );
    expect(rafCallbacks).toHaveLength(0);

    // Switch back: dockview re-attaches the DOM node with scrollTop still 0, then fires visibility.
    setMetrics(el, { clientHeight: 400, scrollHeight: 1800, isConnected: true });
    el.scrollTop = 0;
    visibility.emit(true);
    fireResize();

    expect(el.scrollTop).toBe(1400);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("restores the last scroll position on dock tab switch when scrolled up", () => {
    const visibility = makeVisibilityController();
    const metrics: BoxMetrics = { clientHeight: 400, scrollHeight: 1400, isConnected: true };
    const { getByTestId } = render(
      <PanelVisibilityContext.Provider value={visibility.subscribe}>
        <Harness version={1} scope="a1" metrics={metrics} />
      </PanelVisibilityContext.Provider>,
    );
    const el = getByTestId("scroller");
    userScroll(el, 320);

    nowMs += 5000;

    // Switch away and simulate browser resetting scrollTop to 0.
    setMetrics(el, { clientHeight: 0, scrollHeight: 0, isConnected: false });
    el.scrollTop = 0;
    visibility.emit(false);
    fireResize();

    // Switch back after new messages arrived below.
    setMetrics(el, { clientHeight: 400, scrollHeight: 1900, isConnected: true });
    el.scrollTop = 0;
    visibility.emit(true);
    fireResize();

    expect(el.scrollTop).toBe(320);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("snaps without gliding on DOM re-attach even without PanelVisibilityContext", () => {
    const metrics: BoxMetrics = { clientHeight: 400, scrollHeight: 1400, isConnected: true };
    const { getByTestId } = render(<Harness version={1} scope="a1" metrics={metrics} />);
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(1000);

    nowMs += 5000;

    // Even if ResizeObserver did not fire while detached, a silent reset of scrollTop to 0 snaps.
    el.scrollTop = 0;
    fireResize();

    expect(el.scrollTop).toBe(1000);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("remembers unpinned scroll position across scope switches and remounts", () => {
    const metricsA = { clientHeight: 400, scrollHeight: 1400 };
    const metricsB = { clientHeight: 400, scrollHeight: 2000 };
    const { getByTestId, rerender, unmount } = render(<Harness version={1} scope="a1" metrics={metricsA} />);
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(1000);

    // Scroll up in agent a1.
    userScroll(el, 250);

    // Switch preview panel to agent a2: opens at a2's bottom.
    rerender(<Harness version={1} scope="a2" metrics={metricsB} />);
    expect(el.scrollTop).toBe(1600);
    expect(rafCallbacks).toHaveLength(0);

    // Switch back to agent a1: restores 250.
    rerender(<Harness version={1} scope="a1" metrics={metricsA} />);
    expect(el.scrollTop).toBe(250);
    expect(rafCallbacks).toHaveLength(0);

    // Unmount and remount (top-level tab switch): still restores 250 for a1.
    unmount();
    const remounted = render(<Harness version={1} scope="a1" metrics={metricsA} />);
    expect(remounted.getByTestId("scroller").scrollTop).toBe(250);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("re-docks when the user scrolls back to the bottom", () => {
    const visibility = makeVisibilityController();
    const metrics: BoxMetrics = { clientHeight: 400, scrollHeight: 1400, isConnected: true };
    const { getByTestId } = render(
      <PanelVisibilityContext.Provider value={visibility.subscribe}>
        <Harness version={1} scope="a1" metrics={metrics} />
      </PanelVisibilityContext.Provider>,
    );
    const el = getByTestId("scroller");
    userScroll(el, 200);
    userScroll(el, 980); // Within PINNED_PX of 1000.

    nowMs += 5000;
    setMetrics(el, { clientHeight: 0, scrollHeight: 0, isConnected: false });
    el.scrollTop = 0;
    visibility.emit(false);

    // Content grew while away; switching back jumps straight to the new bottom.
    setMetrics(el, { clientHeight: 400, scrollHeight: 2000, isConnected: true });
    el.scrollTop = 0;
    visibility.emit(true);
    fireResize();

    expect(el.scrollTop).toBe(1600);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("snaps a background tab straight to bottom when shown for the first time later", () => {
    const visibility = makeVisibilityController();
    const hiddenMetrics: BoxMetrics = { clientHeight: 0, scrollHeight: 0, isConnected: false };
    const { getByTestId } = render(
      <PanelVisibilityContext.Provider value={visibility.subscribe}>
        <Harness version={1} scope="bg" metrics={hiddenMetrics} />
      </PanelVisibilityContext.Provider>,
    );
    const el = getByTestId("scroller");
    expect(el.scrollTop).toBe(0);

    // Opened 10 seconds after mount (well past SETTLE_MS).
    nowMs += 10_000;
    act(() => {
      setMetrics(el, { clientHeight: 400, scrollHeight: 1500, isConnected: true });
      visibility.emit(true);
      fireResize();
    });

    expect(el.scrollTop).toBe(1100);
    expect(rafCallbacks).toHaveLength(0);
  });

  it("restores docked and scrolled-up tabs across real Dockview tab switches", () => {
    const scrollers = new Map<string, HTMLDivElement>();
    function DockTab({ api, params }: IDockviewPanelProps<{ scope: string; scrollHeight: number }>) {
      const subscribe = useCallback(
        (listener: VisibilityListener) => {
          const sub = api.onDidVisibilityChange(({ isVisible }) => listener(isVisible));
          return () => sub.dispose();
        },
        [api],
      );
      return (
        <PanelVisibilityContext.Provider value={subscribe}>
          <Inner scope={params.scope} scrollHeight={params.scrollHeight} />
        </PanelVisibilityContext.Provider>
      );
    }
    function Inner({ scope, scrollHeight }: { scope: string; scrollHeight: number }) {
      const ref = useStickToBottom<HTMLDivElement>(1, scope);
      return (
        <div
          ref={(node) => {
            if (node) {
              Object.defineProperty(node, "clientHeight", {
                configurable: true,
                get: () => (node.isConnected ? 400 : 0),
              });
              Object.defineProperty(node, "scrollHeight", {
                configurable: true,
                get: () => (node.isConnected ? scrollHeight : 0),
              });
              scrollers.set(scope, node);
            }
            ref.current = node;
          }}
        >
          <div />
        </div>
      );
    }

    let dock!: DockviewApi;
    render(
      <DockviewReact
        components={{ tab: DockTab }}
        onReady={({ api }) => {
          dock = api;
          api.addPanel({ id: "p1", component: "tab", params: { scope: "docked", scrollHeight: 1400 } });
          api.addPanel({ id: "p2", component: "tab", params: { scope: "reading", scrollHeight: 1600 } });
        }}
      />,
    );

    const dockedEl = scrollers.get("docked")!;
    const readingEl = scrollers.get("reading")!;
    expect(readingEl.scrollTop).toBe(1200);

    // Scroll up in tab 2, then move past the settle window.
    userScroll(readingEl, 280);
    nowMs += 5000;

    const startGlide = vi.spyOn(ScrollGlide.prototype, "start");

    // Switch to tab 1: Dockview detaches tab 2 and attaches tab 1. Simulate browser resetting scrollTop.
    act(() => {
      dockedEl.scrollTop = 0;
      dock.getPanel("p1")!.api.setActive();
      fireResize();
    });
    expect(dockedEl.scrollTop).toBe(1000);
    expect(startGlide).not.toHaveBeenCalled();

    // Switch back to tab 2: restores 280 without gliding or jumping to bottom.
    act(() => {
      readingEl.scrollTop = 0;
      dock.getPanel("p2")!.api.setActive();
      fireResize();
    });
    expect(readingEl.scrollTop).toBe(280);
    expect(startGlide).not.toHaveBeenCalled();
  });
});
