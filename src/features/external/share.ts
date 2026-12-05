import type { ShareMode } from "@/lib/protocol";

/** What an external agent is sent when mentioned, in a few words. */
export function shareSummary(share: ShareMode): string {
  return share === "full" ? "Gets the whole conversation" : "Gets what's new since its last reply";
}
