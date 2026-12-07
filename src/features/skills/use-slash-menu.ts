// The composer's `/` menu: the skills a project offers, what's being typed at the caret, the rows
// for it, and its keys. Like the @-mention menu (features/external/use-composer-mentions.ts).
import { useEffect, useMemo, useState, type KeyboardEvent, type RefObject } from "react";
import type { ProjectId, SkillInfo } from "@/lib/protocol";
import { insertSkill, matchSkills, menuKey, moveActive, offeredSkills, slashQuery } from "./slash";
import { useSkills } from "./store";

/** The skills a composer offers after `/` in `projectId` (`null`: a project being made from a prompt). */
export function useOfferedSkills(projectId: ProjectId | null): readonly SkillInfo[] {
  const { list } = useSkills(projectId);
  return useMemo(() => offeredSkills(list), [list]);
}

export interface SlashMenuState {
  options: SkillInfo[];
  active: number;
  pick: (skill: SkillInfo) => void;
  hover: (index: number) => void;
}

export function useSlashMenu(
  skills: readonly SkillInfo[],
  draft: string,
  textareaRef: RefObject<HTMLTextAreaElement | null>,
  changeDraft: (text: string) => void,
) {
  const [caret, setCaret] = useState(0);
  const [active, setActive] = useState(0);
  // Escape closes the menu for the `/` it was open for.
  const [dismissed, setDismissed] = useState<number | null>(null);
  const query = skills.length > 0 ? slashQuery(draft, Math.min(caret, draft.length)) : null;
  const options = query && query.start !== dismissed ? matchSkills(skills, query.query) : [];
  const index = Math.min(active, Math.max(options.length - 1, 0));
  // Once that `/` is gone, a `/` typed in its place opens the menu again.
  const typing = query !== null;
  useEffect(() => {
    if (!typing) setDismissed(null);
  }, [typing]);

  const pick = (skill: SkillInfo) => {
    const textarea = textareaRef.current;
    if (!query || !textarea) return;
    const next = insertSkill(draft, query.start, textarea.selectionEnd, skill.name);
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
