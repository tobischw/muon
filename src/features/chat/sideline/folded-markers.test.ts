import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { tidyTranscript } from "../tidy/groups";
import { deriveEntryMarkers, type MarkerContext } from "./markers";

const ctx: MarkerContext = { active: false, pendingPermissionId: null, child: () => undefined };

let seq = 0;
function tool(name: string, path?: string, before = "", after = ""): TranscriptItem {
  const key = String(++seq);
  return {
    kind: "tool",
    call: { id: `c${key}`, name, title: `${name} ${key}`, detail: null, childAgentId: null },
    result: { callId: `c${key}`, ok: true, summary: "", output: "", patch: path ? { path, before, after } : null, images: [] },
    finishedAt: seq * 1000 + 500,
    key,
    at: seq * 1000,
  };
}

function transcript(): TranscriptItem[] {
  seq = 0;
  return [
    { kind: "user", turn: 1, text: "Draw it", attachments: [], key: String(++seq), at: 0 },
    tool("write_file", "artifact:flow.mmd", "", "graph TD"),
    tool("screenshot"),
    tool("read_file"),
    tool("write_file", "artifact:flow.mmd", "graph TD", "graph LR"),
    tool("screenshot"),
  ];
}

describe("deriveEntryMarkers", () => {
  it("marks a closed group once, where it starts", () => {
    const items = transcript();
    const entries = tidyTranscript(items, [], { auto: true });
    const markers = deriveEntryMarkers(entries, () => false, ctx);
    expect(markers.map((m) => m.kind)).toEqual(["turn", "folded", "tool", "screenshot"]);
    const folded = markers[1];
    expect(folded).toMatchObject({ key: `steps:${items[1].key}`, title: "Revised flow.mmd 2 times", detail: "3 steps" });
    expect(folded.durationMs).toBe(items[3].kind === "tool" ? items[3].finishedAt! - items[1].at : null);
  });

  it("shows each step of an open group", () => {
    const entries = tidyTranscript(transcript(), [], { auto: true });
    const markers = deriveEntryMarkers(entries, () => true, ctx);
    expect(markers.map((m) => m.kind)).toEqual(["turn", "tool", "screenshot", "tool", "tool", "screenshot"]);
  });

  it("marks a closed run of repeated calls once, with its targets", () => {
    seq = 0;
    const items = [tool("read_file"), tool("read_file"), { kind: "text", text: "Done.", key: "t", at: 9000 } as TranscriptItem];
    const entries = tidyTranscript(items, [], { auto: false, repeats: { working: false } });
    const markers = deriveEntryMarkers(entries, () => false, ctx);
    expect(markers).toHaveLength(1);
    expect(markers[0]).toMatchObject({ kind: "folded", title: "Read 2 files", detail: "1, 2" });
  });

  it("leaves out collapse_steps calls: their group stands for them", () => {
    const items = [...transcript(), tool("collapse_steps")];
    const markers = deriveEntryMarkers(tidyTranscript(items, [], { auto: false }), () => false, ctx);
    expect(markers.some((m) => m.title.startsWith("collapse_steps"))).toBe(false);
  });
});
