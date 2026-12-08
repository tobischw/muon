import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { DAY_LETTERS, REPEAT_CHOICES, toggleDay, type RepeatDraft } from "./recurring";

const DAY_LABELS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
// Monday first, as calendars here read.
const WEEK_ORDER = [1, 2, 3, 4, 5, 6, 0];

/** How a recurring schedule repeats: plain choices, or a cron expression. Times are in `timeZone`. */
export function RepeatPicker({ value, onChange, timeZone }: { value: RepeatDraft; onChange: (draft: RepeatDraft) => void; timeZone: string }) {
  const set = (change: Partial<RepeatDraft>) => onChange({ ...value, ...change });
  const time = <Input type="time" aria-label="Time" value={value.time} onChange={(e) => set({ time: e.target.value })} className="w-auto" />;
  const number = (label: string, field: "hours" | "dayOfMonth", max: number) => (
    <Input
      type="number"
      aria-label={label}
      min={1}
      max={max}
      value={value[field]}
      onChange={(e) => set({ [field]: Number(e.target.value) })}
      className="w-16"
    />
  );

  return (
    <section className="flex flex-col gap-2">
      <span className="text-sm text-muted-foreground">Repeat</span>
      <div className="flex flex-wrap gap-1">
        {REPEAT_CHOICES.map(({ kind, label }) => (
          <Button key={kind} size="sm" variant={value.kind === kind ? "secondary" : "ghost"} aria-pressed={value.kind === kind} onClick={() => set({ kind })} className="h-7">
            {label}
          </Button>
        ))}
      </div>
      <div className="flex min-h-9 flex-wrap items-center gap-2 text-sm text-muted-foreground">
        {value.kind === "weekly" && (
          <div className="flex gap-1" role="group" aria-label="Days">
            {WEEK_ORDER.map((day) => {
              const on = value.days.includes(day);
              return (
                <button
                  key={day}
                  type="button"
                  aria-label={DAY_LABELS[day]}
                  aria-pressed={on}
                  onClick={() => onChange(toggleDay(value, day))}
                  className={cn(
                    "grid size-7 place-items-center rounded-full border text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring/60",
                    on ? "border-foreground bg-foreground text-background" : "text-foreground hover:bg-accent",
                  )}
                >
                  {DAY_LETTERS[day]}
                </button>
              );
            })}
          </div>
        )}
        {value.kind === "hours" && (
          <>
            Every {number("Hours", "hours", 744)} hours from
          </>
        )}
        {value.kind === "monthly" && <>On day {number("Day of the month", "dayOfMonth", 31)}</>}
        {value.kind === "cron" ? (
          <>
            <Input
              aria-label="Cron expression"
              value={value.cron}
              onChange={(e) => set({ cron: e.target.value })}
              placeholder="0 9 * * 1"
              className="w-40 font-mono"
              spellCheck={false}
            />
            <span>minute hour day month weekday</span>
          </>
        ) : (
          <>
            {value.kind !== "hours" && "at"} {time}
          </>
        )}
        <span className="ml-auto text-xs">{timeZone}</span>
      </div>
    </section>
  );
}
