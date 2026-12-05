import { Check, ChevronDown, type LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

// Labels stay on one line; the toolbar truncates the model name instead.
const TRIGGER_CLASS =
  "flex h-8 shrink-0 items-center gap-1 rounded-md px-2 text-sm whitespace-nowrap text-muted-foreground hover:bg-accent hover:text-foreground data-[state=open]:bg-accent data-[state=open]:text-foreground";

/** A quiet text button with a chevron, for the composer's toolbar. */
export function PickerTrigger({ className, children, ...props }: ComponentProps<"button">) {
  return (
    <button type="button" className={cn(TRIGGER_CLASS, className)} {...props}>
      {children}
      <ChevronDown className="size-3.5 shrink-0" />
    </button>
  );
}

// Below this container width the icon stands in for the label. Static strings, so Tailwind finds them.
const COMPACT = {
  sm: { icon: "@sm:hidden", label: "hidden @sm:inline" },
  lg: { icon: "@lg:hidden", label: "hidden @lg:inline" },
};

interface PickerProps {
  label: string;
  heading: string;
  /** Stands in for the label when the toolbar's `@container` is narrower than `compactBelow`. */
  icon?: LucideIcon;
  compactBelow?: keyof typeof COMPACT;
  /** Shows the icon beside the label too, where the label alone wouldn't say what it is. */
  keepIcon?: boolean;
  align?: "start" | "end";
  children: ReactNode;
}

/** A toolbar dropdown: the current value as the trigger, the choices under a small heading. */
export function Picker({ label, heading, icon: Icon, compactBelow = "lg", keepIcon = false, align = "start", children }: PickerProps) {
  const compact = COMPACT[compactBelow];
  return (
    // Not modal: a modal menu locks the whole page (pointer events, scrolling, aria-hidden on
    // everything else) as it opens, and restyling a page holding long transcripts lags.
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <PickerTrigger title={`${heading}: ${label}`}>
          {Icon && <Icon className={cn("size-4", !keepIcon && compact.icon)} />}
          <span className={cn(Icon && compact.label)}>{label}</span>
        </PickerTrigger>
      </DropdownMenuTrigger>
      <DropdownMenuContent align={align} className="w-72">
        <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">{heading}</DropdownMenuLabel>
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

interface ChoiceProps {
  selected: boolean;
  onSelect: () => void;
  hint?: string;
  shortcut?: string;
  disabled?: boolean;
  children: ReactNode;
}

export function Choice({ selected, onSelect, hint, shortcut, disabled, children }: ChoiceProps) {
  return (
    <DropdownMenuItem onSelect={onSelect} disabled={disabled} className="items-start">
      <Check className={cn("mt-0.5 size-4", !selected && "invisible")} />
      <span className="flex flex-1 flex-col">
        {children}
        {hint && <span className="text-xs text-muted-foreground">{hint}</span>}
      </span>
      {shortcut && <DropdownMenuShortcut className="mt-0.5 font-mono tracking-normal">{shortcut}</DropdownMenuShortcut>}
    </DropdownMenuItem>
  );
}
