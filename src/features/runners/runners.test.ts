import { describe, expect, it } from "vitest";
import type { RunnerSummary } from "@/lib/protocol";
import {
  addFormProblem,
  computerLine,
  connectionNotice,
  defaultRunnerId,
  NO_RUNNERS,
  reduceRunners,
  runnerName,
  runnerTooltip,
  sendBlocked,
  takesThisMacsProjects,
  type RunnersState,
} from "./runners";

const local: RunnerSummary = { id: "local", name: "This computer", url: "", local: true, isDefault: true, state: "connected", kind: "own" };
const studio: RunnerSummary = { id: "r_1", name: "Studio", url: "http://127.0.0.1:7390", local: false, isDefault: false, state: "connected", kind: "own" };
const box: RunnerSummary = { id: "r_2", name: "Box", url: "http://box:7390", local: false, isDefault: false, state: "connecting", kind: "own" };

const loaded = (runners: RunnerSummary[]): RunnersState => reduceRunners(NO_RUNNERS, { type: "loaded", runners });

describe("reduceRunners", () => {
  it("keeps this Mac first", () => {
    expect(loaded([studio, local]).list.map((r) => r.id)).toEqual(["local", "r_1"]);
  });

  it("replaces a runner's status in place", () => {
    const state = reduceRunners(loaded([local, studio, box]), { type: "status", runner: { ...studio, state: "unreachable", error: "timed out" } });
    expect(state.list.map((r) => [r.id, r.state])).toEqual([
      ["local", "connected"],
      ["r_1", "unreachable"],
      ["r_2", "connecting"],
    ]);
  });

  it("adds a runner it hasn't seen, after this Mac", () => {
    const state = reduceRunners(loaded([local]), { type: "status", runner: studio });
    expect(state.list.map((r) => r.id)).toEqual(["local", "r_1"]);
  });

  it("moves the default when a status says so", () => {
    const state = reduceRunners(loaded([local, studio]), { type: "status", runner: { ...studio, isDefault: true } });
    expect(state.list.filter((r) => r.isDefault).map((r) => r.id)).toEqual(["r_1"]);
  });

  it("sets the default", () => {
    const state = reduceRunners(loaded([local, studio]), { type: "defaultSet", id: "r_1" });
    expect(defaultRunnerId(state.list)).toBe("r_1");
    expect(state.list.find((r) => r.local)?.isDefault).toBe(false);
  });

  it("falls back to this Mac when the default runner is removed", () => {
    const withDefault = reduceRunners(loaded([local, studio]), { type: "defaultSet", id: "r_1" });
    const state = reduceRunners(withDefault, { type: "removed", id: "r_1" });
    expect(state.list.map((r) => r.id)).toEqual(["local"]);
    expect(defaultRunnerId(state.list)).toBe("local");
  });
});

describe("runner helpers", () => {
  it("defaults to this Mac before anything loads", () => {
    expect(defaultRunnerId([])).toBe("local");
  });

  it("calls the local runner this Mac", () => {
    expect(runnerName(local)).toBe("This Mac");
    expect(runnerName(studio)).toBe("Studio");
  });

  it("says where a thread runs, and the state only when it isn't connected", () => {
    expect(runnerTooltip(studio)).toBe("Runs on Studio");
    expect(runnerTooltip({ ...studio, state: "authFailed" })).toBe("Runs on Studio · Token refused");
  });
});

describe("sendBlocked", () => {
  it("allows sending to a connected runner or an unknown one", () => {
    expect(sendBlocked(studio)).toBeNull();
    expect(sendBlocked(undefined)).toBeNull();
  });

  it("says why otherwise", () => {
    expect(sendBlocked({ ...studio, state: "unreachable" })).toBe("Studio is unreachable");
    expect(sendBlocked({ ...studio, state: "authFailed" })).toBe("Studio refused the token");
    expect(sendBlocked(box)).toBe("Connecting to Box");
  });
});

describe("connectionNotice", () => {
  it("is quiet while connected", () => {
    expect(connectionNotice(studio)).toBeNull();
  });

  it("says the thread keeps running when the runner is unreachable", () => {
    expect(connectionNotice({ ...studio, state: "unreachable" })).toEqual({
      text: "Studio is unreachable. The thread keeps running there; updates resume when it's back.",
      repair: false,
    });
  });

  it("points to pairing again when the token is refused", () => {
    expect(connectionNotice({ ...studio, state: "authFailed" })?.repair).toBe(true);
  });

  it("asks to sign in again when a company sign-in ran out", () => {
    const lapsed = { ...studio, kind: "shared" as const, state: "signInAgain" as const };
    expect(connectionNotice(lapsed)).toEqual({ text: "Sign in again to use Studio.", repair: false });
    expect(sendBlocked(lapsed)).toBe("Sign in again to use Studio.");
  });
});

describe("addFormProblem", () => {
  it("wants an http(s) URL and a token", () => {
    expect(addFormProblem("127.0.0.1:7390", "t")).toBe("Enter the runner's http:// or https:// URL");
    expect(addFormProblem("http://127.0.0.1:7390", " ")).toBe("Paste the token `muon-runner pair-token` printed");
    expect(addFormProblem(" https://studio.tail.ts.net ", "abc")).toBeNull();
  });
});

describe("a shared host", () => {
  const host: RunnerSummary = { id: "r_3", name: "Tobi's Mac", url: "wss://x", local: false, isDefault: false, state: "unreachable", kind: "shared" };
  it("is offline rather than unreachable, and nothing is queued for it", () => {
    expect(sendBlocked(host)).toBe("Tobi's Mac is offline.");
    expect(connectionNotice(host)).toEqual({ text: "Tobi's Mac is offline.", repair: false });
  });
  it("offers to reconnect after the host disconnected this Mac", () => {
    const dropped = { ...host, state: "disconnected" as const };
    expect(connectionNotice(dropped)).toEqual({ text: "Disconnected from Tobi's Mac.", repair: false, reconnect: true });
    expect(sendBlocked(dropped)).toBe("Disconnected from Tobi's Mac.");
  });
  it("says why it refused us, with no pairing to repair", () => {
    const changed = { ...host, state: "authFailed" as const, error: "This isn't the computer you joined. Ask Tobi for a new invite." };
    expect(connectionNotice(changed)?.text).toBe(changed.error);
    expect(connectionNotice(changed)?.repair).toBe(false);
  });
});

describe("computers", () => {
  const owned: RunnerSummary = { ...studio, id: "r_3", url: "ws://100.101.102.103:7390/chamber", profile: "CI box" };
  const shared: RunnerSummary = { ...studio, id: "r_4", url: "wss://tobi.example.org/chamber", kind: "shared" };

  it("lets only this Mac and token runners take this Mac's projects", () => {
    expect([local, studio, owned, shared].map(takesThisMacsProjects)).toEqual([true, true, false, false]);
  });

  it("says whose each computer is, with its profile", () => {
    expect(computerLine(local)).toBeNull();
    expect(computerLine(studio)).toBe("Your runner, paired with a token");
    expect(computerLine(owned)).toBe("Your runner · CI box");
    expect(computerLine({ ...shared, profile: "Team server" })).toBe("Shared with you · Team server");
  });
});
