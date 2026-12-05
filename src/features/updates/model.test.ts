import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import {
  canCheck,
  downloadProgress,
  initialUpdateState,
  plainError,
  reduceUpdate,
  restartWarning,
  shortNotes,
  showsIndicator,
  statusLine,
  workingThreadCount,
  type UpdateEvent,
  type UpdateState,
} from "./model";

const update = { version: "0.2.0", currentVersion: "0.1.0", notes: "- Faster threads" };

function run(...events: UpdateEvent[]): UpdateState {
  return events.reduce(reduceUpdate, initialUpdateState);
}

describe("reduceUpdate", () => {
  it("goes from a check to a downloaded update, counting progress", () => {
    const found = run({ type: "checkStarted" }, { type: "found", update, at: 10 });
    expect(found).toMatchObject({ phase: "available", update, lastChecked: 10 });

    const downloading = [
      { type: "downloadStarted", total: 200 },
      { type: "progress", bytes: 50 },
      { type: "progress", bytes: 50 },
    ].reduce((s, e) => reduceUpdate(s, e as UpdateEvent), found);
    expect(downloading.phase).toBe("downloading");
    expect(downloadProgress(downloading)).toBe(0.5);
    expect(statusLine(downloading)).toBe("Downloading Muon 0.2.0… 50%");

    const ready = reduceUpdate(downloading, { type: "downloaded" });
    expect(ready.phase).toBe("ready");
    expect(statusLine(ready)).toBe("Muon 0.2.0 is ready. Restart to update.");
    expect(reduceUpdate(ready, { type: "installStarted" }).phase).toBe("installing");
  });

  it("returns to idle when up to date and remembers when it checked", () => {
    const state = run({ type: "checkStarted" }, { type: "upToDate", at: 42 });
    expect(state).toMatchObject({ phase: "idle", lastChecked: 42 });
    expect(statusLine(state)).toBe("Muon is up to date");
    expect(statusLine(initialUpdateState)).toBe("Not checked yet");
  });

  it("records which step failed, and allows another check after an error", () => {
    const failed = run({ type: "checkStarted" }, { type: "checkFailed", error: "offline", at: 5 });
    expect(failed).toMatchObject({ phase: "error", error: { stage: "check", message: "offline" }, lastChecked: 5 });
    expect(statusLine(failed)).toBe("Couldn't check for updates");
    expect(canCheck(failed)).toBe(true);

    const badDownload = run(
      { type: "checkStarted" },
      { type: "found", update, at: 1 },
      { type: "downloadStarted", total: null },
      { type: "downloadFailed", error: "InvalidSignature" },
    );
    expect(badDownload.error?.stage).toBe("download");
    expect(statusLine(badDownload)).toBe("Couldn't download Muon 0.2.0");

    const retry = reduceUpdate(badDownload, { type: "checkStarted" });
    expect(retry).toMatchObject({ phase: "checking", update: null, error: null });
  });

  it("ignores events that don't fit the phase", () => {
    const ready = run({ type: "checkStarted" }, { type: "found", update, at: 1 }, { type: "downloaded" });
    expect(canCheck(ready)).toBe(false);
    expect(reduceUpdate(ready, { type: "checkStarted" })).toBe(ready);
    expect(reduceUpdate(initialUpdateState, { type: "progress", bytes: 10 })).toBe(initialUpdateState);
    expect(reduceUpdate(initialUpdateState, { type: "installStarted" })).toBe(initialUpdateState);
  });
});

describe("reading the state", () => {
  it("shows the indicator from discovery to install, never for errors or checks", () => {
    const found = run({ type: "checkStarted" }, { type: "found", update, at: 1 });
    expect(showsIndicator(found)).toBe(true);
    expect(showsIndicator(run({ type: "checkStarted" }))).toBe(false);
    expect(showsIndicator(reduceUpdate(found, { type: "downloadFailed", error: "x" }))).toBe(false);
  });

  it("has no progress fraction without a size", () => {
    const state = run({ type: "checkStarted" }, { type: "found", update, at: 1 }, { type: "downloadStarted", total: null });
    expect(downloadProgress(state)).toBeNull();
    expect(statusLine(state)).toBe("Downloading Muon 0.2.0…");
  });

  it("puts the updater's errors in plain words", () => {
    expect(plainError("The signature verification failed")).toMatch(/signature didn't match/);
    expect(plainError("Could not fetch a valid release JSON from the remote")).toMatch(/No release/);
    expect(plainError("error sending request for url")).toMatch(/Couldn't reach/);
    expect(plainError("something else")).toBe("something else");
  });

  it("cuts long release notes at a line break", () => {
    expect(shortNotes("  short  ")).toBe("short");
    const notes = ["- one", "- two", "- three"].join("\n");
    expect(shortNotes(notes, 12)).toBe("- one\n- two\n\n…");
  });

  it("warns how many threads a restart would stop", () => {
    expect(restartWarning(0)).toBeNull();
    expect(restartWarning(1)).toBe("1 thread is working. Restarting stops it.");
    expect(restartWarning(3)).toBe("3 threads are working. Restarting stops them.");
  });
});

describe("workingThreadCount", () => {
  function info(id: string, parentId: string | null = null): AgentInfo {
    return {
      id,
      parentId,
      rootId: parentId ?? id,
      projectId: "p1",
      kind: parentId ? "subagent" : "thread",
      title: id,
      color: 0,
      options: { model: "m", effort: "high", mode: "autoEdit" },
      cwd: "/tmp",
      branch: null,
      forkedFrom: null,
      createdAt: 0,
    };
  }
  const env = (seq: number, agentId: string, event: AgentEvent): Envelope => ({ seq, agentId, at: seq, event });
  const working: AgentEvent = { type: "status", status: "working", activity: null };

  it("counts threads, not agents, and skips threads in Done", () => {
    const state = applyEvents(initialAgentsState, [
      env(1, "t1", { type: "spawned", agent: info("t1") }),
      env(2, "s1", { type: "spawned", agent: info("s1", "t1") }),
      env(3, "t1", working),
      env(4, "s1", working),
      env(5, "t2", { type: "spawned", agent: info("t2") }),
      env(6, "t3", { type: "spawned", agent: info("t3") }),
      env(7, "t3", working),
    ]);
    expect(workingThreadCount(state)).toBe(2);

    const done = applyEvents(state, [env(8, "t3", { type: "archived", archived: true, automatic: false })]);
    expect(workingThreadCount(done)).toBe(1);
  });
});
