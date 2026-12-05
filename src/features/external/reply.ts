import type { ExternalReplyStatus, Participant } from "@/lib/protocol";

/**
 * The muted line under (or instead of) an external reply; null when the text says it all.
 * `askingAboutFiles`: a file request is waiting for the user.
 */
export function replyNote(
  name: string,
  status: ExternalReplyStatus | "replying",
  error: string | null,
  askingAboutFiles = false,
): string | null {
  switch (status) {
    case "replying":
      return askingAboutFiles ? "Waiting for your answer about files" : `${name} is replying…`;
    case "done":
      return null;
    case "inputRequired":
      return `${name} asked a question. Mention @${name} to answer.`;
    case "failed":
      return `${name} couldn't answer${error ? `: ${error}` : "."}`;
    case "cancelled":
      return "Stopped";
    case "interrupted":
      return `Muon closed while ${name} was replying.`;
  }
}

/** Who wrote a reply in `everJoined`'s thread; a bare id when it's no longer known. */
export function participantOf(
  everJoined: Readonly<Record<string, Participant>>,
  id: string,
): Pick<Participant, "id" | "name" | "icon" | "color" | "source"> {
  return everJoined[id] ?? { id, name: id.slice(id.lastIndexOf("/") + 1), icon: null, source: "" };
}
