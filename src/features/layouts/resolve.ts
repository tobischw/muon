// A layout spec made concrete for one dock: panel refs become panel specs, and what the dock can't
// show is dropped. Pure. Threads always end up first in the sidebar, whatever the spec says.
import type { AgentId, LayoutNode, LayoutSpec, PanelContribution, PanelRef } from "@/lib/protocol";
import { panelKey, type PanelSpec } from "@/features/workspace/panels";

/** Splits nested deeper than this are flattened into one group (the engine's limit, too). */
export const MAX_DEPTH = 3;

export interface LayoutContext {
  /** The thread in focus; none while a new thread's composer is in front. */
  focused: AgentId | null;
  /** The project's other threads, most recent first. */
  others: readonly AgentId[];
  /** Whether a panel kind is one the dock has (`browser` and `terminal` may not exist yet). */
  known: (kind: string) => boolean;
  /** Panels extensions contribute, for `{ "extension": "<id>/<panel>" }` refs. */
  extensionPanels: readonly PanelContribution[];
  /** Where a plain `browser` opens: the focused thread's dev server, when it runs one. */
  serverUrl: string | null;
}

export type ResolvedNode =
  | { kind: "group"; panels: PanelSpec[]; size?: number }
  | { kind: "split"; split: "row" | "column"; children: ResolvedNode[]; size?: number };

export interface ResolvedLayout {
  /** Threads first, then the spec's sidebar views. */
  sidebar: PanelSpec[];
  main: ResolvedNode;
  /** The thread the layout is built around, which ends up in front and focused. */
  focus: PanelSpec;
}

export function resolveLayout(spec: LayoutSpec, ctx: LayoutContext): ResolvedLayout {
  const resolver = new Resolver(ctx);
  const sidebar = [resolver.take({ kind: "threads" })!, ...spec.sidebar.flatMap((ref) => resolver.panel(ref, true))];
  let main = resolver.node(spec.main, 0) ?? { kind: "group", panels: [] };
  // Following the agent is the point: a layout that leaves the thread out still shows it, first.
  const focus = resolver.focus ?? resolver.take(resolver.nextThread());
  if (focus && !resolver.focus) main = withFirst(main, focus);
  return { sidebar, main, focus: focus ?? { kind: "newThread" } };
}

class Resolver {
  private readonly placed = new Set<string>();
  private nextThreadIndex = 0;
  /** Where the thread in focus went (or the composer, when there is none): the first `thread` slot. */
  focus: PanelSpec | null = null;

  constructor(private readonly ctx: LayoutContext) {}

  /** Claims `spec` unless it's already placed (a panel shows in one place only). */
  take(spec: PanelSpec): PanelSpec | null {
    const key = panelKey(spec);
    if (this.placed.has(key)) return null;
    this.placed.add(key);
    return spec;
  }

  /** The thread in focus first (or the composer), then the others, then the composer again. */
  nextThread(): PanelSpec {
    const { focused, others } = this.ctx;
    const index = this.nextThreadIndex++;
    const id = index === 0 ? focused : others[index - 1];
    return id ? { kind: "agent", agentId: id } : { kind: "newThread" };
  }

  node(node: LayoutNode, depth: number): ResolvedNode | null {
    if ("panels" in node) return this.group(node.panels, node.size);
    if (depth >= MAX_DEPTH) return this.group(flatten(node), node.size);
    const children = node.children.flatMap((child) => this.node(child, depth + 1) ?? []);
    if (children.length === 0) return null;
    // A split left with one child is just that child, in the split's place.
    if (children.length === 1) return withSize(children[0], node.size ?? children[0].size);
    return withSize({ kind: "split", split: node.split, children: fitSizes(children) }, node.size);
  }

  private group(refs: readonly PanelRef[], size: number | undefined): ResolvedNode | null {
    const panels = refs.flatMap((ref) => this.panel(ref, false));
    return panels.length > 0 ? withSize({ kind: "group", panels }, size) : null;
  }

  panel(ref: PanelRef, inSidebar: boolean): PanelSpec[] {
    const spec = this.specOf(ref, inSidebar);
    const taken = spec && this.take(spec);
    const isFocus = ref === "thread" || (typeof ref === "object" && "thread" in ref && ref.thread === this.ctx.focused);
    if (taken && isFocus && !this.focus) this.focus = taken;
    return taken ? [taken] : [];
  }

  private specOf(ref: PanelRef, inSidebar: boolean): PanelSpec | null {
    const { known } = this.ctx;
    if (typeof ref === "string") {
      // Threads is placed first in the sidebar already, wherever else a spec puts it.
      if (ref === "threads") return null;
      if (ref === "thread") return inSidebar ? null : this.nextThread();
      if (ref === "browser") return known("browser") ? browser(this.ctx.serverUrl) : null;
      return known(ref) && STANDALONE.has(ref) ? ({ kind: ref } as PanelSpec) : null;
    }
    if ("browser" in ref) return known("browser") ? browser(ref.browser) : null;
    if ("thread" in ref) return ref.thread === this.ctx.focused || this.ctx.others.includes(ref.thread) ? { kind: "agent", agentId: ref.thread } : null;
    const [extensionId, panelId] = ref.extension.split("/");
    const panel = this.ctx.extensionPanels.find((p) => p.extensionId === extensionId && p.id === panelId);
    return panel ? { kind: "extension", extensionId, panelId, title: panel.title } : null;
  }
}

/**
 * Kinds a bare string may name: the ones that need nothing to show. `file`, `diff` and the like
 * need parameters a layout doesn't have. `browser` and `terminal` may not exist in this build,
 * which `known` decides.
 */
const STANDALONE: ReadonlySet<string> = new Set(["fileTree", "changes", "artifacts", "processes", "search", "project", "terminal", "newThread"]);

// The browser kind belongs to another feature and may not be in `PanelSpec` yet.
const browser = (url: string | null): PanelSpec => (url ? { kind: "browser", url } : { kind: "browser" }) as unknown as PanelSpec;

function flatten(node: LayoutNode): PanelRef[] {
  return "panels" in node ? [...node.panels] : node.children.flatMap(flatten);
}

function withSize(node: ResolvedNode, size: number | undefined): ResolvedNode {
  const { size: _old, ...rest } = node;
  return size !== undefined && size > 0 && size < 1 ? { ...rest, size } : rest;
}

/** Siblings' sizes, scaled down to fit when together they ask for more than everything. */
function fitSizes(children: ResolvedNode[]): ResolvedNode[] {
  const total = children.reduce((sum, child) => sum + (child.size ?? 0), 0);
  const unsized = children.some((child) => child.size === undefined);
  // Leave unsized siblings a little room, too.
  const room = unsized ? 0.9 : 1;
  if (total <= room) return children;
  return children.map((child) => (child.size === undefined ? child : { ...child, size: (child.size / total) * room }));
}

function withFirst(node: ResolvedNode, panel: PanelSpec): ResolvedNode {
  if (node.kind === "group") return { ...node, panels: [panel, ...node.panels] };
  const [first, ...rest] = node.children;
  return { ...node, children: [withFirst(first, panel), ...rest] };
}

/**
 * Each child's fraction of its split, adding up to 1: sized children keep theirs and the unsized
 * share the rest evenly; with every child sized, they're scaled to fill.
 */
export function shares(children: readonly { size?: number }[]): number[] {
  const sized = children.reduce((sum, child) => sum + (child.size ?? 0), 0);
  const unsized = children.filter((child) => child.size === undefined).length;
  if (unsized === 0) return children.map((child) => child.size! / sized);
  const rest = Math.max(1 - sized, 0) / unsized;
  return children.map((child) => child.size ?? rest);
}

/** The panel specs a layout places, sidebar first, in order. */
export function placedPanels(layout: ResolvedLayout): PanelSpec[] {
  const walk = (node: ResolvedNode): PanelSpec[] => (node.kind === "group" ? node.panels : node.children.flatMap(walk));
  return [...layout.sidebar, ...walk(layout.main)];
}
