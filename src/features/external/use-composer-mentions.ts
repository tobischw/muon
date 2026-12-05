// The composer's @-mention menu: what's being typed at the caret, the options for it, and keys.
import { useState, type KeyboardEvent, type RefObject } from "react";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { mentionOptions, type MentionOption } from "./composer-mentions";
import { insertMention, mentionQuery } from "./mentions";

/** Who a composer can mention, and who its thread is already shared with. */
export interface MentionConfig {
  agents: readonly ExternalAgentSummary[];
  joined: readonly string[];
}

export interface MentionMenuState {
  options: MentionOption[];
  active: number;
  pick: (option: MentionOption) => void;
  hover: (index: number) => void;
}

export function useComposerMentions(
  config: MentionConfig | undefined,
  draft: string,
  textareaRef: RefObject<HTMLTextAreaElement | null>,
  changeDraft: (text: string) => void,
) {
  const [caret, setCaret] = useState(0);
  const [active, setActive] = useState(0);
  // Escape closes the menu for the `@` it was open for.
  const [dismissed, setDismissed] = useState<number | null>(null);
  const query = config ? mentionQuery(draft, Math.min(caret, draft.length)) : null;
  const options = query && query.start !== dismissed ? mentionOptions(config?.agents ?? [], query.query) : [];
  const index = Math.min(active, Math.max(options.length - 1, 0));

  const pick = (option: MentionOption) => {
    const textarea = textareaRef.current;
    if (!query || !textarea) return;
    const next = insertMention(draft, query.start, textarea.selectionEnd, option.insert);
    changeDraft(next.text);
    setCaret(next.caret);
    setActive(0);
    requestAnimationFrame(() => {
      textarea.focus();
      textarea.setSelectionRange(next.caret, next.caret);
    });
  };

  /** Handles the menu's keys; true when the event was its. */
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (options.length === 0 || e.nativeEvent.isComposing) return false;
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) setActive((index + step + options.length) % options.length);
    else if (e.key === "Enter" || e.key === "Tab") pick(options[index]);
    else if (e.key === "Escape") setDismissed(query?.start ?? null);
    else return false;
    e.preventDefault();
    e.stopPropagation();
    return true;
  };

  const trackCaret = () => setCaret(textareaRef.current?.selectionStart ?? 0);
  const menu: MentionMenuState | null =
    options.length > 0 ? { options, active: index, pick, hover: setActive } : null;
  return { menu, onKeyDown, trackCaret };
}
