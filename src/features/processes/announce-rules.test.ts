import { describe, expect, it } from "vitest";
import type { ProcessInfo } from "@/lib/protocol";
import { announceAtStart, announceLater, LONG_RUNNING_MS, dockedProcesses } from "./announce-rules";

const proc = (fields: Partial<ProcessInfo>) =>
  ({ id: "p", command: "npm run dev", background: false, startedAt: 0, status: { state: "running" }, ports: [], ...fields }) as ProcessInfo;

describe("announcing processes", () => {
  it("announces background processes and terminals right away", () => {
    expect(announceAtStart(proc({ background: true }))).toBe(true);
    expect(announceAtStart(proc({ background: false }))).toBe(false);
    expect(announceAtStart(proc({ background: true, status: { state: "exited", code: 0 } }))).toBe(false);
    expect(announceAtStart(proc({ background: true, terminal: true }))).toBe(true);
  });

  it("announces foreground commands only once they've run a while", () => {
    expect(announceLater(proc({}), LONG_RUNNING_MS - 1)).toBe(false);
    expect(announceLater(proc({}), LONG_RUNNING_MS)).toBe(true);
    expect(announceLater(proc({ status: { state: "exited", code: 0 } }), LONG_RUNNING_MS * 2)).toBe(false);
  });
});

describe("dockedProcesses", () => {
  it("docks servers at once and builds once they run long, oldest first", () => {
    const server = proc({ id: "s", background: true, startedAt: 5 });
    const build = proc({ id: "b", startedAt: 1 });
    expect(dockedProcesses([server, build], 100).map((p) => p.id)).toEqual(["s"]);
    expect(dockedProcesses([server, build], LONG_RUNNING_MS + 1).map((p) => p.id)).toEqual(["b", "s"]);
  });
});
