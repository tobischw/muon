import { cn } from "@/lib/utils";

interface SegmentedProps<T extends string> {
  options: Record<T, string>;
  value: T;
  onChange: (value: T) => void;
  className?: string;
}

/** A small two-or-three-way toggle, e.g. Preview | Source. */
export function Segmented<T extends string>({ options, value, onChange, className }: SegmentedProps<T>) {
  return (
    <div className={cn("flex rounded-md border p-0.5", className)}>
      {(Object.keys(options) as T[]).map((option) => (
        <button
          key={option}
          type="button"
          aria-pressed={value === option}
          onClick={() => onChange(option)}
          className={cn(
            "rounded px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:text-foreground",
            value === option && "bg-accent text-foreground",
          )}
        >
          {options[option]}
        </button>
      ))}
    </div>
  );
}
