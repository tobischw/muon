import type { MentionOption } from "./composer-mentions";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { cn } from "@/lib/utils";

interface MentionMenuProps {
  options: readonly MentionOption[];
  active: number;
  onPick: (option: MentionOption) => void;
  onHover: (index: number) => void;
}

/** Who can be @-mentioned, above the composer while an `@name` is being typed. */
export function MentionMenu({ options, active, onPick, onHover }: MentionMenuProps) {
  return (
    <div
      role="listbox"
      aria-label="Mention"
      className="absolute bottom-full left-2 z-20 mb-2 w-72 overflow-hidden rounded-xl border bg-popover p-1 shadow-md"
    >
      {options.map((option, i) => (
        <button
          key={option.id}
          type="button"
          role="option"
          aria-selected={i === active}
          title={option.tooltip || undefined}
          // Keep focus (and the caret) in the textarea.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onPick(option)}
          onMouseEnter={() => onHover(i)}
          className={cn("flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-left", i === active && "bg-accent")}
        >
          <ParticipantAvatar name={option.name} icon={option.icon} className="size-5" />
          <span className="min-w-0 flex-1 truncate text-sm">{option.name}</span>
          <span className="max-w-[45%] shrink-0 truncate text-xs text-muted-foreground">{option.detail}</span>
        </button>
      ))}
    </div>
  );
}
