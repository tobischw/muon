import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { entryRuns, runKey } from "./step-runs";
import type { TranscriptEntry } from "./tidy/groups";

const meta = (key: string) => ({ key, at: 0 });
const tool = (key: string, name = "read_file", childAgentId: string | null = null): TranscriptEntry => ({
  kind: "item",
  item: {
    kind: "tool",
    call: { id: key, name, title: "Read a.ts", detail: null, childAgentId },
    result: { callId: key, ok: true, summary: "3 lines", output: "", patch: null, images: ["a.png"] },
    ...meta(key),
  } as TranscriptItem,
});
const text = (key: string): TranscriptEntry => ({ kind: "item", item: { kind: "text", text: "Hi", ...meta(key) } });
const thinking = (key: string): TranscriptEntry => ({ kind: "item", item: { kind: "thinking", text: "Hm", ...meta(key) } });

const shape = (entries: TranscriptEntry[]) =>
  entryRuns(entries).map((run) => (run.kind === "single" ? "single" : `steps×${run.entries.length}`));

describe("entryRuns", () => {
  it("gathers consecutive tool and thinking rows, and keeps prose apart", () => {
    expect(shape([tool("1"), thinking("2"), tool("3"), text("4"), tool("5")])).toEqual(["steps×3", "single", "steps×1"]);
  });

  it("keeps subagent cards and screenshot cards out of a run", () => {
    expect(shape([tool("1"), tool("2", "task", "child"), tool("3"), tool("4", "screenshot")])).toEqual([
      "steps×1",
      "single",
      "steps×1",
      "single",
    ]);
  });

  it("names a run after its first entry, so it stays mounted as it grows", () => {
    const [run] = entryRuns([tool("7"), tool("8")]);
    expect(run.kind === "steps" && runKey(run)).toBe("run:7");
  });
});
