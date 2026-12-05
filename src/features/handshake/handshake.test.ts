import { describe, expect, it } from "vitest";
import type { EngineInfo } from "@/lib/protocol";
import { checkEngine, compareEngine, staleEngineMessage } from "./handshake";

const engine = (protocol: string, canRestart = false): EngineInfo => ({ protocol, version: "0.1.0", canRestart });

describe("compareEngine", () => {
  it("is current when the fingerprints match", () => {
    expect(compareEngine("abc123def456", engine("abc123def456", true))).toEqual({ kind: "current" });
  });

  it("is stale when they differ, offering a restart only when the launcher can rebuild", () => {
    expect(compareEngine("new", engine("old", true))).toEqual({ kind: "stale", canRestart: true });
    expect(compareEngine("new", engine("old"))).toEqual({ kind: "stale", canRestart: false });
  });

  it("is stale without a restart when the engine predates the handshake", () => {
    expect(compareEngine("new", null)).toEqual({ kind: "stale", canRestart: false });
  });
});

describe("checkEngine", () => {
  it("compares with what the engine reports", async () => {
    expect(await checkEngine("same", async () => engine("same"))).toEqual({ kind: "current" });
  });

  it("treats a missing engine_info command as an older engine", async () => {
    const unknownCommand = () => Promise.reject(new Error("Command engine_info not found"));
    expect(await checkEngine("new", unknownCommand)).toEqual({ kind: "stale", canRestart: false });
  });
});

describe("staleEngineMessage", () => {
  it("names the way back that's available", () => {
    expect(staleEngineMessage(true)).toBe("Muon's engine is older than its interface. Restart Muon to finish updating.");
    expect(staleEngineMessage(false)).toBe("Muon's engine is older than its interface. Quit and reopen Muon to finish updating.");
  });
});
