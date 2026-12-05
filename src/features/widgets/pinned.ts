// The pinned card above the composer: what it says while collapsed, when it's closed, and when a
// widget waiting for the user opens it. Pure.
import type { AgentId } from "@/lib/protocol";
import { isWaiting, type WidgetItem } from "./item";

/** Titles named in the collapsed line before the rest are counted. */
const NAMED = 3;
/** A title's length in the collapsed line. */
const TITLE_CHARS = 24;
/** Threads whose closed card is remembered; the oldest are forgotten past this. */
const REMEMBERED = 200;

/** The collapsed card's titles: "Dev server · Settings", "A · B · C +2". */
export function pinnedSummary(items: readonly WidgetItem[]): string {
  const titles = items.slice(0, NAMED).map((item) => clip(item.widget.title?.trim() || "Widget"));
  const more = items.length - NAMED;
  return titles.join(" · ") + (more > 0 ? ` +${more}` : "");
}

function clip(title: string): string {
  return title.length > TITLE_CHARS ? `${title.slice(0, TITLE_CHARS - 1).trimEnd()}…` : title;
}

/** Each widget at its current version: closing the card remembers these. */
export function pinnedVersions(items: readonly WidgetItem[]): string[] {
  return items.map((item) => `${item.widget.id}@${item.widget.version}`);
}

/**
 * Closed while every widget is one the user closed the card on, at the version they saw. A new pin
 * or a new version opens it again, and a widget its agent waits on always shows.
 */
export function isClosed(closedOn: readonly string[] | undefined, items: readonly WidgetItem[]): boolean {
  if (!closedOn || items.some(isWaiting)) return false;
  return pinnedVersions(items).every((version) => closedOn.includes(version));
}

/** Remembers that the card was closed on these versions, for this agent, forgetting the oldest agents. */
export function closeOn(
  closed: Readonly<Record<AgentId, string[]>>,
  agentId: AgentId,
  versions: string[],
): Record<AgentId, string[]> {
  const others = Object.entries(closed).filter(([id]) => id !== agentId);
  return Object.fromEntries([...others.slice(-(REMEMBERED - 1)), [agentId, versions]]);
}

/** The widgets the agent waits on, by id: a new version of one isn't a new arrival. */
export function waitingIds(items: readonly WidgetItem[]): string[] {
  return items.filter(isWaiting).map((item) => item.widget.id);
}

/** Whether a widget started waiting since `before`; `null` is the first look, when nothing has arrived. */
export function newlyWaiting(before: readonly string[] | null, now: readonly string[]): boolean {
  return before !== null && now.some((id) => !before.includes(id));
}
