// How a message sent while the agent works reaches it: at its next step (steer) or after this turn (queue).
import type { MessageMode } from "@/lib/protocol";

/** What the composer asks for: a mode, or stopping the agent and sending right after. */
export type SendAction = MessageMode | "stopAndSend";

export const SEND_MODES: readonly MessageMode[] = ["steer", "queue"];

export const MODE_LABEL: Record<MessageMode, string> = { steer: "Next step", queue: "After turn" };

export const MODE_HINT: Record<MessageMode, string> = {
  steer: "Reads it before its next step",
  queue: "Reads it when this turn ends",
};

export const MODE_PLACEHOLDER: Record<MessageMode, string> = {
  steer: "Sent at its next step",
  queue: "Sent after this turn",
};

export const STOP_AND_SEND_SHORTCUT = "⌘⌥↵";

type KeyChord = { key: string; shiftKey: boolean; altKey: boolean; metaKey: boolean; ctrlKey: boolean };

/**
 * The send a key press asks for, given the selected mode: Enter sends in it, ⌥Enter in the
 * other one, ⌘⌥Enter stops and sends. Null when the key isn't a send (⇧Enter is a newline).
 */
export function sendActionFor(chord: KeyChord, selected: MessageMode): SendAction | null {
  if (chord.key !== "Enter" || chord.shiftKey) return null;
  if (!chord.altKey) return selected;
  return chord.metaKey || chord.ctrlKey ? "stopAndSend" : otherMode(selected);
}

/** The shortcut that sends in `mode` while `selected` is chosen. */
export function shortcutFor(mode: MessageMode, selected: MessageMode): string {
  return mode === selected ? "↵" : "⌥↵";
}

function otherMode(mode: MessageMode): MessageMode {
  return mode === "steer" ? "queue" : "steer";
}
