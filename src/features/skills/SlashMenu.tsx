import type { SkillInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { sourceLabel } from "./slash";

interface SlashMenuProps {
  options: readonly SkillInfo[];
  active: number;
  onPick: (skill: SkillInfo) => void;
  onHover: (index: number) => void;
}

/** Skills to start, above the composer while a `/name` is being typed at the start of a line. */
export function SlashMenu({ options, active, onPick, onHover }: SlashMenuProps) {
  return (
    <div
      role="listbox"
      aria-label="Skills"
      className="absolute bottom-full left-2 z-20 mb-2 w-[min(36rem,calc(100%-1rem))] overflow-hidden rounded-xl border bg-popover p-1 shadow-md"
    >
      {options.map((skill, i) => (
        <button
          key={skill.path}
          type="button"
          role="option"
          aria-selected={i === active}
          title={skill.description || undefined}
          // Keep focus (and the caret) in the textarea.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onPick(skill)}
          onMouseEnter={() => onHover(i)}
          className={cn("flex w-full items-baseline gap-2 rounded-lg px-2 py-1.5 text-left", i === active && "bg-accent")}
        >
          <span className="shrink-0 text-sm font-medium">/{skill.name}</span>
          {skill.argumentHint && <span className="shrink-0 text-xs text-muted-foreground">{skill.argumentHint}</span>}
          <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">{skill.description}</span>
          <span className="max-w-[30%] shrink-0 truncate text-xs text-muted-foreground">{sourceLabel(skill)}</span>
        </button>
      ))}
    </div>
  );
}
