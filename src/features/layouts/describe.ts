// What a layout spec looks like in words and as a small picture: the wireframe of its panels, and
// the line that describes an agent's or a person's spec, which comes without a profile's
// description. Pure.
import type { LayoutNode, LayoutSpec, PanelRef } from "@/lib/protocol";
import { shares } from "./resolve";

const NAMES: Record<string, string> = {
  fileTree: "Files",
  changes: "Changes",
  artifacts: "Artifacts",
  processes: "Processes",
  search: "Search",
  project: "Project",
  terminal: "Terminal",
  browser: "Browser",
  newThread: "New thread",
};

/** How many other groups a description names, to keep it to one line. */
const MAX_PLACES = 2;

interface Place {
  refs: readonly PanelRef[];
  /** Child indexes from the root down to the group. */
  path: number[];
  /** The splits along `path`: `splits[i]` holds `path[i]`. */
  splits: ("row" | "column")[];
}

/** One line, e.g. "Browser beside the thread, Processes behind it". */
export function describeSpec(spec: LayoutSpec): string {
  const places = placesOf(spec.main, [], []);
  const home = places.find((p) => p.refs.some(isThread)) ?? places[0];
  const clauses = places
    .filter((place) => place !== home)
    .slice(0, MAX_PLACES)
    .map((place) => `${nameOf(place.refs[0])} ${relation(home, place)}`);
  const behind = home.refs.filter((ref) => !isThread(ref)).map(nameOf);
  if (behind.length > 0) clauses.push(`${list(behind)} behind it`);
  const line = clauses.join(", ") || "Just the thread";
  return line[0].toUpperCase() + line.slice(1);
}

function placesOf(node: LayoutNode, path: number[], splits: Place["splits"]): Place[] {
  if ("panels" in node) return [{ refs: node.panels, path, splits }];
  return node.children.flatMap((child, i) => placesOf(child, [...path, i], [...splits, node.split]));
}

/** Where `place` sits from the thread's group: decided by the split that parts them. */
function relation(home: Place, place: Place): string {
  let depth = 0;
  while (home.path[depth] === place.path[depth]) depth++;
  if (place.splits[depth] === "row") return "beside the thread";
  return place.path[depth] > home.path[depth] ? "under the thread" : "above the thread";
}

const isThread = (ref: PanelRef) => ref === "thread" || (typeof ref === "object" && "thread" in ref);

function nameOf(ref: PanelRef): string {
  if (typeof ref === "string") return ref === "thread" ? "another thread" : (NAMES[ref] ?? ref);
  if ("browser" in ref) return "Browser";
  if ("thread" in ref) return "another thread";
  return ref.extension.split("/")[1] ?? ref.extension;
}

function list(names: string[]): string {
  return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** A box of the picture, in fractions of its width and height. */
export interface GlyphBox {
  x: number;
  y: number;
  w: number;
  h: number;
  /** The box the thread in focus goes in. */
  thread: boolean;
}

/** The sidebar's share of the picture's width. */
const SIDEBAR = 0.24;
/** The gap between boxes, in fractions too. */
const GAP = 0.06;

/** The spec as boxes: the sidebar at the left, then the groups as they split the rest. */
export function glyphBoxes(spec: LayoutSpec): GlyphBox[] {
  const boxes: GlyphBox[] = [{ x: 0, y: 0, w: SIDEBAR, h: 1, thread: false }];
  let threadPlaced = false;
  const walk = (node: LayoutNode, x: number, y: number, w: number, h: number) => {
    if ("panels" in node) {
      const thread = !threadPlaced && node.panels.some(isThread);
      threadPlaced ||= thread;
      boxes.push({ x, y, w, h, thread });
      return;
    }
    const row = node.split === "row";
    const extent = (row ? w : h) - GAP * (node.children.length - 1);
    let at = row ? x : y;
    shares(node.children).forEach((share, i) => {
      const size = extent * share;
      if (row) walk(node.children[i], at, y, size, h);
      else walk(node.children[i], x, at, w, size);
      at += size + GAP;
    });
  };
  walk(spec.main, SIDEBAR + GAP, 0, 1 - SIDEBAR - GAP, 1);
  return boxes;
}

/** A box of the picture in pixels: its outline is drawn half a pixel in, so it stays crisp. */
export interface WireframeRect {
  x: number;
  y: number;
  width: number;
  height: number;
  thread: boolean;
}

/** The spec drawn `width` × `height` pixels: one outlined rect per box, none thinner than half a pixel. */
export function wireframeRects(spec: LayoutSpec, width: number, height: number): WireframeRect[] {
  return glyphBoxes(spec).map((box) => ({
    x: box.x * width + 0.5,
    y: box.y * height + 0.5,
    width: Math.max(box.w * width - 1, 0.5),
    height: Math.max(box.h * height - 1, 0.5),
    thread: box.thread,
  }));
}
