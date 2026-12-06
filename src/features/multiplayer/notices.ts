// The one-line notices shared threads add to the transcript (docs/multiplayer/ux.md §7, §9, §14). Pure.
import type { MemberId } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { pausedLine, possessive } from "./people";

export type SharedNoticeItem = Extract<TranscriptItem, { kind: "turnPaused" | "turnTakenOver" | "waitingForBudget" | "scheduleRunMissed" }>;

/** `nameOf` names a member ("You" for you); `time` formats a time of day. */
export function sharedNoticeText(item: SharedNoticeItem, nameOf: (member: MemberId | undefined) => string, time: (at: number) => string, payer?: MemberId): string {
  switch (item.kind) {
    case "turnPaused":
      return pausedLine({ turn: item.turn, reason: item.reason, loop: item.loop, at: item.at }, nameOf(item.loop), time(item.at));
    case "turnTakenOver":
      return `${nameOf(item.to)} took over this turn.`;
    case "waitingForBudget": {
      const who = nameOf(item.member);
      return who === "You" ? "Waiting: your daily budget is used up" : `Waiting: ${possessive(who)} daily budget is used up`;
    }
    case "scheduleRunMissed": {
      const who = payer ? nameOf(payer) : null;
      const missed = `Missed the ${time(item.due)} run.`;
      return who && who !== "You" ? `${missed} ${who} was offline.` : missed;
    }
  }
}
