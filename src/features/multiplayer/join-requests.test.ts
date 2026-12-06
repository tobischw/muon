import { describe, expect, it } from "vitest";
import {
  askedAgo,
  letInHint,
  notifiesNatively,
  projectNameOf,
  requestChanges,
  requestCounts,
  requestHeadline,
  requestNotification,
  requestsFor,
  requestsLabel,
  splitLabel,
} from "./join-requests";
import type { RunnerSummary } from "@/lib/protocol";
import type { WaitingPerson } from "./requests";

const person = (device: string, extra: Partial<WaitingPerson> = {}): WaitingPerson => ({
  runner: "local",
  projectId: "p_shop",
  device,
  label: "David (Crd-docs)",
  role: "collaborator",
  code: "997 598",
  expires: 900_000,
  since: 0,
  ...extra,
});

describe("wording", () => {
  it("names the person apart from the device in brackets", () => {
    expect(splitLabel("David (Crd-docs)")).toEqual({ name: "David", device: "Crd-docs" });
    expect(splitLabel("Mom")).toEqual({ name: "Mom", device: null });
    expect(splitLabel("Ana (work) (laptop)")).toEqual({ name: "Ana (work)", device: "laptop" });
  });

  it("says who wants to join what, as which role", () => {
    expect(requestHeadline(person("d_1"), "shop-app")).toBe("David wants to join shop-app as Collaborator");
    expect(requestHeadline(person("d_1", { role: "viewer" }), null)).toBe("David wants to join as Viewer");
    expect(requestNotification(person("d_1"), "shop-app")).toEqual({ title: "David wants to join shop-app", body: "Code 997 598" });
    expect(letInHint(person("d_1"))).toBe("Only if David reads you the same code.");
  });

  it("says how long they've waited", () => {
    expect(askedAgo(0, 59_000)).toBe("just now");
    expect(askedAgo(0, 60_000)).toBe("1 min ago");
    expect(askedAgo(0, 14 * 60_000 + 30_000)).toBe("14 min ago");
  });

  it("counts people", () => {
    expect(requestsLabel(1)).toBe("1 person wants to join");
    expect(requestsLabel(3)).toBe("3 people want to join");
  });
});

describe("projectNameOf", () => {
  it("names a project open here, else one a runner lists, else none", () => {
    const projects = [{ id: "p_shop", name: "shop-app", path: "/code/shop", isGit: true }];
    const runners = [{ id: "r_1", projects: [{ id: "p_team", name: "team-site" }] }] as unknown as RunnerSummary[];
    expect(projectNameOf("p_shop", projects, runners)).toBe("shop-app");
    expect(projectNameOf("p_team", projects, runners)).toBe("team-site");
    expect(projectNameOf("", projects, runners)).toBeNull();
    expect(projectNameOf("p_gone", projects, runners)).toBeNull();
  });
});

describe("requestCounts", () => {
  it("counts requests overall and per project", () => {
    const counts = requestCounts([person("d_1"), person("d_2"), person("d_3", { projectId: "p_blog" })]);
    expect(counts).toEqual({ total: 3, byProject: { p_shop: 2, p_blog: 1 } });
    expect(requestCounts([])).toEqual({ total: 0, byProject: {} });
  });
});

describe("requestChanges", () => {
  it("announces new requests once and closes the ones handled or lapsed", () => {
    const first = requestChanges([], [person("d_1")]);
    expect(first.arrived.map((p) => p.device)).toEqual(["d_1"]);
    expect(first.gone).toEqual([]);

    const same = requestChanges([person("d_1")], [person("d_1"), person("d_2")]);
    expect(same.arrived.map((p) => p.device)).toEqual(["d_2"]);

    const handled = requestChanges([person("d_1"), person("d_2")], [person("d_2")]);
    expect(handled).toEqual({ arrived: [], gone: ["d_1"] });
  });

  it("announces again when the same device asks with another code", () => {
    const again = requestChanges([person("d_1")], [person("d_1", { code: "123 456" })]);
    expect(again.arrived.map((p) => p.code)).toEqual(["123 456"]);
  });
});

describe("notifiesNatively", () => {
  it("notifies only in the background, with notifications on, for someone else's device", () => {
    const background = { focused: false, enabled: true };
    expect(notifiesNatively(person("d_1"), background)).toBe(true);
    expect(notifiesNatively(person("d_1"), { focused: true, enabled: true })).toBe(false);
    expect(notifiesNatively(person("d_1"), { focused: false, enabled: false })).toBe(false);
    expect(notifiesNatively(person("d_1", { yours: true }), background)).toBe(false);
  });
});

describe("requestsFor", () => {
  it("lists the project's requests first, each group oldest first", () => {
    const list = requestsFor("p_shop", [
      person("blog", { projectId: "p_blog", since: 1 }),
      person("late", { since: 9 }),
      person("early", { since: 2 }),
    ]);
    expect(list.map((p) => p.device)).toEqual(["early", "late", "blog"]);
  });
});
