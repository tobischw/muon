// Other people's places in a transcript, for the sideline (docs/multiplayer/ux.md §6): the rows
// presence names, where each person is on the track, and marks stacked where several are together.
// Pure.
import type { TranscriptEntry } from "../tidy/groups";
import { toTrackY } from "./layout";

/**
 * A transcript row as presence names it: its key here and its time. Keys are numbered on each
 * desktop; times come from the host, so they're the same everywhere.
 */
export interface Place {
  key: string;
  at: number;
}

/** The transcript's rows in order: a folded group, then the steps in it. */
export function transcriptPlaces(entries: readonly TranscriptEntry[]): Place[] {
  return entries.flatMap((entry): Place[] => {
    if (entry.kind === "item") return [{ key: entry.item.key, at: entry.item.at }];
    const { key, items } = entry.group;
    const first = items[0];
    return first ? [{ key, at: first.at }, ...items.map((item) => ({ key: item.key, at: item.at }))] : [];
  });
}

/** The time of row `key`, or null when there's no such row. */
export function timeOf(places: readonly Place[], key: string): number | null {
  return places.find((p) => p.key === key)?.at ?? null;
}

/**
 * The row to show someone at time `at` on: the last row at or before it that's on screen here
 * (`shown`), else the first shown row. A step inside a closed group isn't shown; its group is.
 */
export function rowAt(places: readonly Place[], at: number, shown: (key: string) => boolean): string | null {
  let row: string | null = null;
  for (const place of places) {
    if (!shown(place.key)) continue;
    if (place.at > at) return row ?? place.key;
    row = place.key;
  }
  return row;
}

/** The row at the middle of the view: the last one whose top is above `middle`, else the first. */
export function rowAtMiddle(rows: readonly { key: string; top: number }[], middle: number): string | null {
  let row: string | null = rows[0]?.key ?? null;
  for (const r of rows) {
    if (r.top > middle) break;
    row = r.key;
  }
  return row;
}

/** Someone else in this transcript: where they are, and whether they've gone idle. */
export interface Peer {
  member: string;
  label: string;
  color: number;
  /** The time of the row they're at. */
  itemAt: number;
  idle: boolean;
}

export interface PeerMark extends Peer {
  /** The row it stands for here, for jumping there. */
  key: string;
  y: number;
}

/** Each peer's mark on the track, at the row they're at; none until the transcript is measured. */
export function peerMarks(
  peers: readonly Peer[],
  places: readonly Place[],
  offsets: ReadonlyMap<string, number>,
  scrollHeight: number,
  trackHeight: number,
): PeerMark[] {
  if (scrollHeight <= 0) return [];
  return peers.flatMap((peer) => {
    const key = rowAt(places, peer.itemAt, (k) => offsets.has(k));
    const offset = key === null ? undefined : offsets.get(key);
    return key === null || offset === undefined ? [] : [{ ...peer, key, y: toTrackY(offset, scrollHeight, trackHeight) }];
  });
}

/** Marks closer than this on the track stack into one. */
export const STACK_GAP = 8;

export interface PeerStack {
  y: number;
  /** Active people first, then by name. */
  marks: PeerMark[];
}

/** Marks within `gap` of a stack's first mark join it, so people at the same spot don't hide each other. */
export function stackMarks(marks: readonly PeerMark[], gap = STACK_GAP): PeerStack[] {
  const stacks: PeerStack[] = [];
  for (const mark of [...marks].sort((a, b) => a.y - b.y)) {
    const last = stacks.at(-1);
    if (last && mark.y - last.y < gap) last.marks.push(mark);
    else stacks.push({ y: mark.y, marks: [mark] });
  }
  const order = (a: PeerMark, b: PeerMark) => Number(a.idle) - Number(b.idle) || a.label.localeCompare(b.label);
  for (const stack of stacks) stack.marks.sort(order);
  return stacks;
}

/** "Ana is here", "Ana and Sam are here", "Ana, Sam and 2 others are here". */
export function hereLine(names: readonly string[]): string {
  switch (names.length) {
    case 0:
      return "";
    case 1:
      return `${names[0]} is here`;
    case 2:
      return `${names[0]} and ${names[1]} are here`;
    case 3:
      return `${names[0]}, ${names[1]} and ${names[2]} are here`;
    default:
      return `${names[0]}, ${names[1]} and ${names.length - 2} others are here`;
  }
}
