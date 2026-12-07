// What the composer marks in its draft: @-mentions of external agents in their colors, and
// `/skill` tokens that start a skill, quietly. Pure.
import type { HighlightRun } from "@/components/TextareaHighlights";
import { mentionStyle, participantColor } from "@/features/external/color";
import { splitMentions, type Mentionable } from "@/features/external/mentions";
import { splitSkillTokens } from "@/features/skills/slash";

/** A `/skill` token in the draft: a ring and a light fill, which add no padding. */
export const SKILL_MARK = "rounded-[3px] bg-muted ring-1 ring-border";

export function composerMarks<T extends Mentionable & { color?: string | null }>(
  text: string,
  agents: readonly T[],
  skills: ReadonlySet<string>,
): HighlightRun[] {
  return splitSkillTokens(text, skills).flatMap((run): HighlightRun[] =>
    run.skill
      ? [{ text: run.text, className: SKILL_MARK }]
      : splitMentions(run.text, agents).map((part) =>
          part.agent ? { text: part.text, style: mentionStyle(participantColor(part.agent)) } : { text: part.text },
        ),
  );
}
