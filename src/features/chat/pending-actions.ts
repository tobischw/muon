// What the user can do with a message that waits for the agent.
import type { AgentStatus } from "@/lib/protocol";
import { isActive, type QueuedMessage } from "@/store/agents";

export type PendingAction = "interrupt" | "edit" | "cancel";

export const PENDING_ACTION_LABEL: Record<PendingAction, string> = {
  interrupt: "Interrupt now",
  edit: "Edit",
  cancel: "Cancel",
};

/** Whose waiting message it is, as far as its actions go. */
export type PendingOwner = "yours" | "theirs, you approve" | "theirs";

/**
 * The hover actions on a waiting message. Interrupting stops a turn, so it's offered only while
 * the agent works. Editing puts the text back in the composer; its files are already sent, so a
 * message with attachments can't be edited. Someone else's message is theirs to edit or send
 * early; an approver may still cancel it.
 */
export function pendingActions(
  status: AgentStatus,
  message: Pick<QueuedMessage, "attachments">,
  owner: PendingOwner = "yours",
): PendingAction[] {
  if (owner !== "yours") return owner === "theirs" ? [] : ["cancel"];
  const actions: PendingAction[] = [];
  if (isActive(status)) actions.push("interrupt");
  if (message.attachments.length === 0) actions.push("edit");
  actions.push("cancel");
  return actions;
}
