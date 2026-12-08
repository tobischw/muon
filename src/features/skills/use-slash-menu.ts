// The composer's `/` menu: the skills a project offers and extensions' prompt commands, what's
// being typed at the caret, the rows for it, and its keys. Like the @-mention menu
// (features/external/use-composer-mentions.ts).
import { useEffect, useMemo, useState, type KeyboardEvent, type RefObject } from "react";
import type { ProjectId, SkillInfo } from "@/lib/protocol";
import { insertPrompt, insertSkill, matchSkills, menuKey, moveActive, offeredSkills, slashQuery, type SlashOption } from "./slash";
import { useSkills } from "./store";

/** The skills a composer offers after `/` in `projectId` (`null`: a project being made from a prompt). */
export function useOfferedSkills(projectId: ProjectId | null): readonly SkillInfo[] {
  const { list } = useSkills(projectId);
  return useMemo(() => offeredSkills(list), [list]);
}

export interface SlashMenuState {
  options: SlashOption[];
  active: number;
  pick: (option: SlashOption) => void;
  hover: (index: number) => void;
}

export function useSlashMenu(
  rows: readonly SlashOption[],
  draft: string,
  textareaRef: RefObject<HTMLTextAreaElement | null>,
  changeDraft: (text: string) => void,
) {
  const [caret, setCaret] = useState(0);
  const [active, setActive] = useState(0);
  // Escape closes the menu for the `/` it was open for.
  const [dismissed, setDismissed] = useState<number | null>(null);
  const query = rows.length > 0 ? slashQuery(draft, Math.min(caret, draft.length)) : null;
  const options = query && query.start !== dismissed ? matchSkills(rows, query.query) : [];
  const index = Math.min(active, Math.max(options.length - 1, 0));
  // Once that `/` is gone, a `/` typed in its place opens the menu again.
  const typing = query !== null;
  useEffect(() => {
    if (!typing) setDismissed(null);
  }, [typing]);

  const pick = (option: SlashOption) => {
    const textarea = textareaRef.current;
    if (!query || !textarea) return;
    const next =
      option.kind === "skill"
        ? insertSkill(draft, query.start, textarea.selectionEnd, option.name)
        : insertPrompt(draft, query.start, textarea.selectionEnd, option.text);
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
    const key = menuKey(e.key);
    if (!key) return false;
    if (key === "next" || key === "previous") setActive(moveActive(index, key === "next" ? 1 : -1, options.length));
    else if (key === "pick") pick(options[index]);
    else setDismissed(query?.start ?? null);
    e.preventDefault();
    e.stopPropagation();
    return true;
  };

  const trackCaret = () => {
    setCaret(textareaRef.current?.selectionStart ?? 0);
    setActive(0);
  };
  const menu: SlashMenuState | null = options.length > 0 ? { options, active: index, pick, hover: setActive } : null;
  return { menu, onKeyDown, trackCaret };
}
