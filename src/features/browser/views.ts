// The native webviews behind browser panels (src-tauri/src/browser). Each follows its panel's
// viewport element and hides while the panel is hidden or something is drawn over it. Calls for
// one page go out in order, and placements are coalesced: while one is on its way, only the
// latest wanted placement is sent next, so dragging a sash never queues up stale bounds.
import { api, type BrowserBounds, type BrowserCommand } from "@/lib/api";
import { isCovered, NO_OCCLUSION, watchOverlays, type Occlusion } from "./overlays";
import { usePages } from "./pages";

interface View {
  id: string;
  element: HTMLElement | null;
  /** What to open once it's first shown; null once it's open, or after it failed to. */
  url: string | null;
  shown: boolean;
  created: boolean;
  /** Where it should be, and the key of where it was last sent ("" for hidden). */
  want: BrowserBounds | null;
  sent: string;
  placing: boolean;
  closeTimer: ReturnType<typeof setTimeout> | null;
}

/** How many frames to keep measuring after a change, through transitions. */
const SETTLE_FRAMES = 12;

const views = new Map<string, View>();
/** Calls per page, kept after its view is gone so a reopened panel waits for the close. */
const queues = new Map<string, Promise<void>>();
let resizes: ResizeObserver | null = null;
let occlusion: Occlusion = NO_OCCLUSION;
let stopWatching: (() => void) | null = null;
let frame: number | null = null;
let framesLeft = 0;

/** A page's id, from its dock panel's (`browser:<uuid>`): plain characters only, as webview labels need. */
export function browserIdOf(panelId: string): string {
  return panelId
    .replace(/^browser:/, "")
    .replace(/[^A-Za-z0-9-]/g, "-")
    .slice(-64);
}

/** Where a page goes: its viewport's box, or nowhere while hidden, empty or covered. Pure. */
export function placementFor(view: { shown: boolean; hasPage: boolean }, box: BrowserBounds | null, over: Occlusion): BrowserBounds | null {
  if (!view.shown || !view.hasPage || !box || box.width < 1 || box.height < 1) return null;
  return isCovered(box, over) ? null : box;
}

export function placementKey(bounds: BrowserBounds | null): string {
  if (!bounds) return "";
  const r = (n: number) => Math.round(n * 2) / 2;
  return `${r(bounds.x)},${r(bounds.y)},${r(bounds.width)},${r(bounds.height)}`;
}

/** A panel's viewport mounted; `url` is opened once it's shown. Remounting the same page keeps it. */
export function mountView(id: string, element: HTMLElement, url: string | null): void {
  let view = views.get(id);
  if (!view) {
    view = { id, element: null, url, shown: false, created: false, want: null, sent: "", placing: false, closeTimer: null };
    views.set(id, view);
  }
  if (view.closeTimer !== null) clearTimeout(view.closeTimer);
  view.closeTimer = null;
  view.element = element;
  resizes ??= new ResizeObserver(() => syncViews());
  resizes.observe(element);
  startWatching();
  syncViews();
}

/**
 * The viewport unmounted. The page closes unless the panel mounts again right away, as it does
 * when it moves to another group, or under StrictMode.
 */
export function unmountView(id: string): void {
  const view = views.get(id);
  if (!view?.element) return;
  resizes?.unobserve(view.element);
  view.element = null;
  view.closeTimer = setTimeout(() => {
    views.delete(id);
    usePages.getState().forget(id);
    enqueue(id, async () => {
      if (view.created) await api.browserClose(id).catch(warn("close"));
    });
    if (views.size === 0) stopWatchingAll();
  }, 0);
}

export function showView(id: string, shown: boolean): void {
  const view = views.get(id);
  if (!view || view.shown === shown) return;
  view.shown = shown;
  place(view);
}

export function navigateView(id: string, url: string): void {
  const view = views.get(id);
  if (!view) return;
  if (view.created) {
    enqueue(id, () => api.browserNavigate(id, url).catch(fail(id)));
  } else {
    view.url = url;
    place(view);
  }
}

export function commandView(id: string, command: BrowserCommand): void {
  const view = views.get(id);
  if (!view?.created) return;
  if (command === "stop") usePages.getState().update(id, (page) => ({ ...page, loading: false }));
  enqueue(id, () => api.browserCommand(id, command).catch(warn(command)));
}

/** Whether any page is on screen, for routing keys when the app can't tell which has focus. */
export function shownViewIds(): string[] {
  return [...views.values()].filter((v) => v.sent !== "").map((v) => v.id);
}

/** Measures every page now and for a few frames after, as layout settles. */
export function syncViews(): void {
  framesLeft = SETTLE_FRAMES;
  frame ??= requestAnimationFrame(tick);
}

function tick() {
  frame = null;
  views.forEach(place);
  if (--framesLeft > 0) frame = requestAnimationFrame(tick);
}

function place(view: View) {
  const r = view.element?.isConnected ? view.element.getBoundingClientRect() : null;
  const box = r ? { x: r.left, y: r.top, width: r.width, height: r.height } : null;
  view.want = placementFor({ shown: view.shown, hasPage: view.created || view.url !== null }, box, occlusion);
  if (view.placing || placementKey(view.want) === view.sent) return;
  view.placing = true;
  enqueue(view.id, async () => {
    while (placementKey(view.want) !== view.sent) {
      const next = view.want;
      const key = placementKey(next);
      if (view.created) {
        await api.browserPlace(view.id, next).catch(warn("place"));
      } else if (next && view.url) {
        const url = view.url;
        view.url = null;
        try {
          await api.browserOpen(view.id, url, next);
          view.created = true;
        } catch (err) {
          fail(view.id)(err);
          view.want = null;
        }
      } else {
        // Nothing to open: stay closed until there's an address.
        view.want = null;
      }
      view.sent = view.created ? key : "";
    }
    view.placing = false;
  });
}

function enqueue(id: string, work: () => Promise<void>) {
  const next = (queues.get(id) ?? Promise.resolve()).then(work);
  queues.set(id, next);
  void next.then(() => {
    if (queues.get(id) === next) queues.delete(id);
  });
}

function startWatching() {
  if (stopWatching) return;
  const stopOverlays = watchOverlays((next) => {
    occlusion = next;
    // At once, not next frame: a menu opening over a page shouldn't wait.
    views.forEach(place);
  });
  // Moving to a display with another scale changes nothing in CSS pixels, but the page must be
  // placed again in the new scale.
  let scale = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
  const onScale = () => {
    scale.removeEventListener("change", onScale);
    scale = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
    scale.addEventListener("change", onScale);
    syncViews();
  };
  scale.addEventListener("change", onScale);
  window.addEventListener("resize", syncViews);
  stopWatching = () => {
    stopOverlays();
    scale.removeEventListener("change", onScale);
    window.removeEventListener("resize", syncViews);
  };
}

function stopWatchingAll() {
  stopWatching?.();
  stopWatching = null;
  occlusion = NO_OCCLUSION;
}

function fail(id: string) {
  return (err: unknown) => usePages.getState().update(id, (page) => ({ ...page, loading: false, error: String(err) }));
}

function warn(what: string) {
  return (err: unknown) => console.warn(`browser: couldn't ${what} a page`, err);
}
