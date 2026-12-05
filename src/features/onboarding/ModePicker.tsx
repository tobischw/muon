import { useId } from "react";
import type { PermissionMode } from "@/lib/protocol";

interface ModeChoice {
  mode: PermissionMode;
  label: string;
  description: string;
  recommended?: boolean;
}

const MODES: ModeChoice[] = [
  {
    mode: "fullAuto",
    label: "Auto-allow",
    description:
      "Agents edit files and run commands without asking. Each thread works on its own branch in a separate worktree, so your checkout stays untouched.",
    recommended: true,
  },
  { mode: "autoEdit", label: "Auto-edit", description: "Edits freely; asks before running commands that aren't read-only." },
  { mode: "ask", label: "Ask", description: "Asks before edits and commands." },
];

/** The permission mode as three selectable cards. */
export function ModePicker({ value, onChange }: { value: PermissionMode; onChange: (mode: PermissionMode) => void }) {
  const name = useId();

  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="sr-only">Permissions</legend>
      {MODES.map((m) => (
        <label
          key={m.mode}
          className="group flex cursor-pointer gap-3 rounded-xl border p-4 transition-colors hover:bg-accent/50 has-checked:border-foreground has-focus-visible:ring-[3px] has-focus-visible:ring-ring/50"
        >
          <input
            type="radio"
            name={name}
            value={m.mode}
            checked={value === m.mode}
            onChange={() => onChange(m.mode)}
            className="sr-only"
          />
          <span className="flex flex-1 flex-col gap-1">
            <span className="flex items-center gap-2 font-medium">
              {m.label}
              {m.recommended && <RecommendedBadge />}
            </span>
            <span className="text-sm leading-snug text-muted-foreground">{m.description}</span>
          </span>
          <span
            aria-hidden
            className="mt-0.5 grid size-4 shrink-0 place-items-center rounded-full border group-has-checked:border-foreground"
          >
            <span className="size-2 rounded-full bg-foreground opacity-0 group-has-checked:opacity-100" />
          </span>
        </label>
      ))}
    </fieldset>
  );
}

function RecommendedBadge() {
  return (
    <span className="rounded-full bg-status-working/12 px-2 py-0.5 text-xs font-medium text-status-working">
      Recommended
    </span>
  );
}
