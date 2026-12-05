import { describe, expect, it } from "vitest";
import type { MarketplaceEntry, MarketplaceResults, MarketplaceSourceSummary } from "@/lib/protocol";
import {
  appendUnique,
  canLoadMore,
  countLabel,
  emptyList,
  failed,
  listKeys,
  loadMore,
  received,
  retry,
  sync,
  type MarketplaceFilter,
  type MarketplaceList,
  type Step,
} from "./marketplace-list";

const entry = (id: string, source = "muon"): MarketplaceEntry => ({
  id,
  source,
  displayName: id,
  description: "",
  publisher: { id: "acme", displayName: "Acme", verified: false },
  categories: [],
  keywords: [],
  icon: null,
  downloads: 0,
  updatedAt: "2026-12-01T00:00:00Z",
  latest: "1.0.0",
  compatible: true,
  installed: null,
  featured: false,
  permissions: [],
  contributes: {},
  rating: null,
});

const source = (id: string, overrides: Partial<MarketplaceSourceSummary> = {}): MarketplaceSourceSummary => ({
  id,
  name: id,
  url: `https://${id}.dev`,
  enabled: true,
  extensionCount: null,
  fetchedAt: 1,
  error: null,
  ...overrides,
});

const browse: MarketplaceFilter = { text: "", category: null, contributes: null, source: null, sort: "relevance" };
const search = (text: string): MarketplaceFilter => ({ ...browse, text });
const SOURCES = [source("muon")];
const keysFor = (filter: MarketplaceFilter, sources = SOURCES, generation = 0) => listKeys(filter, sources, generation);
const page = (ids: string[], total: number, nextCursor: string | null): MarketplaceResults => ({ entries: ids.map((id) => entry(id)), total, nextCursor });
const ids = (state: MarketplaceList) => state.entries.map((e) => e.id);

/** Answers the step's request with `results`. */
function answer(step: Step, results: MarketplaceResults): Step {
  if (!step.request) throw new Error("expected a request");
  return received(step.state, step.request.ticket, results);
}

/** A list showing a first page of a..b with more to come. */
function shown(filter = browse): MarketplaceList {
  return answer(sync(emptyList, filter, keysFor(filter)), page(["a", "b"], 4, "c1")).state;
}

describe("marketplace list", () => {
  it("asks for the contribution kind and starts over when it changes", () => {
    const agents: MarketplaceFilter = { ...browse, contributes: "externalAgents" };
    expect(sync(emptyList, browse, keysFor(browse)).request?.query.contributes).toEqual([]);
    const state = shown();
    const step = sync(state, agents, keysFor(agents));
    expect(step.request).toMatchObject({ mode: "first", query: { contributes: ["externalAgents"] } });
    expect(step.request?.query.cursor).toBeUndefined();
  });

  it("asks for the sort, starts over when it changes, and doesn't pull featured entries up", () => {
    expect(sync(emptyList, browse, keysFor(browse)).request?.query.sort).toBe("relevance");
    expect(shown().sorted).toBe(false);
    const topRated: MarketplaceFilter = { ...browse, sort: "rating" };
    const step = sync(shown(), topRated, keysFor(topRated));
    expect(step.request).toMatchObject({ mode: "first", query: { sort: "rating" } });
    expect(answer(step, page(["c"], 1, null)).state.sorted).toBe(true);
  });

  it("starts with the first page and appends the next one with its cursor", () => {
    const first = sync(emptyList, browse, keysFor(browse));
    expect(first.request).toMatchObject({ mode: "first", query: { text: "", category: null, source: null } });
    expect(first.request?.query.cursor).toBeUndefined();

    const state = answer(first, page(["a", "b"], 4, "c1")).state;
    expect(ids(state)).toEqual(["a", "b"]);
    expect(canLoadMore(state)).toBe(true);

    const more = loadMore(state);
    expect(more.request).toMatchObject({ mode: "more", query: { cursor: "c1" } });
    const last = answer(more, page(["c", "d"], 4, null)).state;
    expect(ids(last)).toEqual(["a", "b", "c", "d"]);
    expect(canLoadMore(last)).toBe(false);
    expect(loadMore(last).request).toBeNull();
  });

  it("never runs two loads at once", () => {
    const more = loadMore(shown());
    expect(loadMore(more.state).request).toBeNull();
  });

  it("drops entries a later page repeats", () => {
    const more = loadMore(shown());
    expect(ids(answer(more, page(["b", "c"], 4, null)).state)).toEqual(["a", "b", "c"]);
  });

  it("drops answers for an older query", () => {
    const old = sync(emptyList, search("th"), keysFor(search("th")));
    const fresh = sync(old.state, search("theme"), keysFor(search("theme")));
    const stale = received(fresh.state, old.request!.ticket, page(["old"], 1, null));
    expect(stale.state).toBe(fresh.state);
    expect(ids(answer(fresh, page(["new"], 1, null)).state)).toEqual(["new"]);
  });

  it("keeps the old entries until a new filter's first page lands", () => {
    const next = sync(shown(), search("x"), keysFor(search("x")));
    expect(next.request).toMatchObject({ mode: "first", query: { text: "x" } });
    expect(ids(next.state)).toEqual(["a", "b"]);
    expect(next.state.searching).toBe(false);
    expect(canLoadMore(next.state)).toBe(false);

    const landed = answer(next, page(["x"], 1, null)).state;
    expect(ids(landed)).toEqual(["x"]);
    expect(landed.searching).toBe(true);
    expect(landed.shownKey).toBe(landed.keys?.filter);
  });

  it("treats enabling or disabling a source as a new filter", () => {
    const before = keysFor(browse, [source("muon"), source("acme")]);
    const after = keysFor(browse, [source("muon"), source("acme", { enabled: false })]);
    expect(after.filter).not.toBe(before.filter);
  });

  it("reloads everything shown in one page when a source refetches", () => {
    const more = loadMore(shown());
    const state = answer(more, page(["c"], 4, "c2")).state;
    const refreshed = sync(state, browse, keysFor(browse, [source("muon", { fetchedAt: 2 })]));
    expect(refreshed.request).toMatchObject({ mode: "refresh", query: { pageSize: 3 } });
    expect(refreshed.request?.query.cursor).toBeUndefined();

    const landed = answer(refreshed, page(["a", "b2", "c"], 5, "r1")).state;
    expect(ids(landed)).toEqual(["a", "b2", "c"]);
    expect(landed.nextCursor).toBe("r1");
    expect(landed.shownKey).toBe(state.shownKey);
  });

  it("asks for at most 200 entries when refreshing", () => {
    const many = { ...shown(), entries: Array.from({ length: 250 }, (_, i) => entry(`e${i}`)) };
    const refreshed = sync(many, browse, keysFor(browse, SOURCES, 1));
    expect(refreshed.request?.query.pageSize).toBe(200);
  });

  it("waits for a page being loaded before refreshing", () => {
    const more = loadMore(shown());
    const refreshKeys = keysFor(browse, SOURCES, 1);
    const queued = sync(more.state, browse, refreshKeys);
    expect(queued.request).toBeNull();
    expect(sync(queued.state, browse, refreshKeys).request).toBeNull();

    const afterPage = received(queued.state, more.request!.ticket, page(["c", "d"], 4, null));
    expect(ids(afterPage.state)).toEqual(["a", "b", "c", "d"]);
    expect(afterPage.request).toMatchObject({ mode: "refresh", query: { pageSize: 4 } });
  });

  it("restarts the first page when refreshed before anything is shown", () => {
    const first = sync(emptyList, browse, keysFor(browse));
    const again = sync(first.state, browse, keysFor(browse, SOURCES, 1));
    expect(again.request).toMatchObject({ mode: "first" });
    expect(received(again.state, first.request!.ticket, page(["stale"], 1, null)).state).toBe(again.state);
  });

  it("does nothing when the keys are unchanged", () => {
    const state = shown();
    expect(sync(state, browse, keysFor(browse))).toEqual({ state, request: null });
  });

  it("keeps the entries when a later page fails, and retries it", () => {
    const more = loadMore(shown());
    const broken = failed(more.state, more.request!.ticket, "offline").state;
    expect(ids(broken)).toEqual(["a", "b"]);
    expect(broken.error).toEqual({ message: "offline", mode: "more" });
    expect(canLoadMore(broken)).toBe(false);

    const again = retry(broken);
    expect(again.request).toMatchObject({ mode: "more", query: { cursor: "c1" } });
    expect(again.state.error).toBeNull();
  });

  it("clears another filter's entries when a first page fails", () => {
    const next = sync(shown(), search("x"), keysFor(search("x")));
    const broken = failed(next.state, next.request!.ticket, "offline").state;
    expect(broken.entries).toEqual([]);
    expect(retry(broken).request).toMatchObject({ mode: "first", query: { text: "x" } });
  });

  it("ignores failures of superseded requests", () => {
    const old = sync(emptyList, search("a"), keysFor(search("a")));
    const fresh = sync(old.state, search("ab"), keysFor(search("ab")));
    expect(failed(fresh.state, old.request!.ticket, "late").state).toBe(fresh.state);
  });
});

describe("appendUnique", () => {
  it("tells the same id in two sources apart", () => {
    const merged = appendUnique([entry("a", "muon")], [entry("a", "acme"), entry("a", "muon")]);
    expect(merged.map((e) => `${e.source}/${e.id}`)).toEqual(["muon/a", "acme/a"]);
  });
});

describe("countLabel", () => {
  it("counts extensions while browsing and results while searching", () => {
    expect(countLabel(1280, false)).toBe("1,280 extensions");
    expect(countLabel(1, false)).toBe("1 extension");
    expect(countLabel(12, true)).toBe("12 results");
    expect(countLabel(1, true)).toBe("1 result");
    expect(countLabel(0, true)).toBeNull();
  });
});
