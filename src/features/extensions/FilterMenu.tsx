import { ChevronDown } from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

interface FilterMenuProps {
  label: string;
  /** null is "All". */
  value: string | null;
  options: { value: string; label: string }[];
  onChange: (value: string | null) => void;
}

const ALL = "\0all";

/** A small "Category: All ▾" picker. */
export function FilterMenu({ label, value, options, onChange }: FilterMenuProps) {
  const current = options.find((o) => o.value === value)?.label ?? "All";
  return (
    <DropdownMenu>
      <DropdownMenuTrigger className="flex h-7 min-w-0 items-center gap-1 rounded-md px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground">
        <span className="truncate">
          {label}: <span className="text-foreground">{current}</span>
        </span>
        <ChevronDown className="size-3 shrink-0" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="min-w-40">
        <DropdownMenuRadioGroup value={value ?? ALL} onValueChange={(next) => onChange(next === ALL ? null : next)}>
          <DropdownMenuRadioItem value={ALL}>All</DropdownMenuRadioItem>
          {options.map((o) => (
            <DropdownMenuRadioItem key={o.value} value={o.value}>
              {o.label}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
