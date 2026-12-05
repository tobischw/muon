import { describe, expect, it } from "vitest";
import type { EngineEvent } from "@/lib/protocol";
import { applyRuntimeSetup, failedRuntime, setupLine } from "./runtime-setup";

type Event = Extract<EngineEvent, { type: "runtimeSetup" }>;

const event = (fields: Partial<Event>): Event => ({
  type: "runtimeSetup",
  runtime: "uv",
  extensionId: "muon.web-research",
  phase: "downloading",
  received: 0,
  total: 0,
  error: null,
  ...fields,
});

describe("runtime setup", () => {
  it("tracks a download per extension and drops it when it ends", () => {
    let setups = applyRuntimeSetup({}, event({}));
    expect(setupLine(setups["muon.web-research"])).toBe("Setting up uv…");
    setups = applyRuntimeSetup(setups, event({ received: 5, total: 20 }));
    expect(setupLine(setups["muon.web-research"])).toBe("Setting up uv… 25%");
    expect(applyRuntimeSetup(setups, event({ phase: "ready" }))).toEqual({});
    expect(applyRuntimeSetup(setups, event({ phase: "failed", error: "offline" }))).toEqual({});
  });

  it("ignores setups no extension asked for", () => {
    const setups = {};
    expect(applyRuntimeSetup(setups, event({ extensionId: null }))).toBe(setups);
  });

  it("finds the runtime to retry from the problems", () => {
    expect(failedRuntime([])).toBeNull();
    expect(failedRuntime([{ at: 1, contribution: "mcpServers.fetch", message: "crashed" }])).toBeNull();
    expect(failedRuntime([{ at: 1, contribution: "runtimes.uv", message: "Couldn't set up uv." }])).toBe("uv");
  });
});
