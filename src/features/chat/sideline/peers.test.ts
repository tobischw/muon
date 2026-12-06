import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import type { TranscriptEntry } from "../tidy/groups";
import { TRACK_INSET } from "./layout";
import { hereLine, peerMarks, rowAt, rowAtMiddle, stackMarks, timeOf, transcriptPlaces, type Peer, type PeerMark } from "./peers";

const text = (key: string, at: number): TranscriptItem => ({ kind: "text", key, at, text: "" }) as TranscriptItem;

const entries: TranscriptEntry[] = [
  { kind: "item", item: text("1", 100) },
  {
    kind: "group",
    group: { key: "g_5", label: "Read files", source: "auto", items: [text("5", 200), text("6", 300)], steps: 2 },
  },
  { kind: "item", item: text("9", 400) },
];

describe("transcriptPlaces", () => {
  it("lists the rows in order, a group before its steps, each with its time", () => {
    expect(transcriptPlaces(entries)).toEqual([
      { key: "1", at: 100 },
      { key: "g_5", at: 200 },
      { key: "5", at: 200 },
      { key: "6", at: 300 },
      { key: "9", at: 400 },
    ]);
  });

  it("finds a row's time", () => {
    const places = transcriptPlaces(entries);
    expect(timeOf(places, "6")).toBe(300);
    expect(timeOf(places, "nope")).toBeNull();
  });
});

describe("rowAt", () => {
  const places = transcriptPlaces(entries);
  const all = () => true;

  it("puts a time on the last row at or before it", () => {
    expect(rowAt(places, 300, all)).toBe("6");
    expect(rowAt(places, 350, all)).toBe("6");
    expect(rowAt(places, 999, all)).toBe("9");
  });

  it("uses a closed group's row for a step folded inside it", () => {
    const closed = (key: string) => key !== "5" && key !== "6";
    expect(rowAt(places, 300, closed)).toBe("g_5");
  });

  it("puts a time before everything on the first row, and nothing on an empty transcript", () => {
    expect(rowAt(places, 1, all)).toBe("1");
    expect(rowAt([], 1, all)).toBeNull();
  });
});

describe("rowAtMiddle", () => {
  it("takes the last row starting above the middle of the view", () => {
    const rows = [
      { key: "1", top: 0 },
      { key: "2", top: 400 },
      { key: "3", top: 900 },
    ];
    expect(rowAtMiddle(rows, 500)).toBe("2");
    expect(rowAtMiddle(rows, -10)).toBe("1");
    expect(rowAtMiddle([], 0)).toBeNull();
  });
});

describe("peerMarks", () => {
  const peer = (member: string, itemAt: number): Peer => ({ member, label: member, color: 1, itemAt, idle: false });

  it("puts each person at their row's place on the track", () => {
    const offsets = new Map([
      ["1", 0],
      ["g_5", 500],
      ["9", 1000],
    ]);
    const marks = peerMarks([peer("Ana", 300), peer("Sam", 100)], transcriptPlaces(entries), offsets, 1000, 116);
    expect(marks.map((m) => [m.member, m.key, m.y])).toEqual([
      ["Ana", "g_5", TRACK_INSET + 50],
      ["Sam", "1", TRACK_INSET],
    ]);
  });

  it("shows nobody before the transcript is measured", () => {
    expect(peerMarks([peer("Ana", 300)], transcriptPlaces(entries), new Map(), 0, 100)).toEqual([]);
  });
});

describe("stackMarks", () => {
  const mark = (label: string, y: number, idle = false): PeerMark => ({ member: label, label, color: 1, itemAt: 0, idle, key: "1", y });

  it("stacks people at the same spot, active ones first", () => {
    const stacks = stackMarks([mark("Sam", 52, true), mark("Ana", 50), mark("Kim", 54), mark("Lee", 90)]);
    expect(stacks.map((s) => [s.y, s.marks.map((m) => m.label)])).toEqual([
      [50, ["Ana", "Kim", "Sam"]],
      [90, ["Lee"]],
    ]);
  });
});

describe("hereLine", () => {
  it("names who's at a spot in one line", () => {
    expect(hereLine(["Ana"])).toBe("Ana is here");
    expect(hereLine(["Ana", "Sam"])).toBe("Ana and Sam are here");
    expect(hereLine(["Ana", "Sam", "Kim", "Lee"])).toBe("Ana, Sam and 2 others are here");
  });
});
