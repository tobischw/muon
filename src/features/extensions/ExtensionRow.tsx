import { Highlighted } from "@/components/search/Highlighted";
import { cn } from "@/lib/utils";
import { ExtensionIcon } from "./ExtensionIcon";

interface ExtensionRowProps {
  icon: string | null;
  name: string;
  version: string;
  /** One line: the description, or the problem count. */
  line: string;
  /** "Built-in", a source name, … */
  label?: string | null;
  glyph?: { char: string; label: string } | null;
  /** The source's star rating, "★ 4.6 (128)", with what it means for the tooltip. */
  rating?: { label: string; description: string } | null;
  selected: boolean;
  onSelect: () => void;
  /** The search, to mark where the name and line match it. */
  query?: string;
  /** The skills it adds, "Skills: a, b", with their descriptions as the tooltip. */
  skills?: { text: string; title: string } | null;
}

/** One extension in the list column: icon, name and version, one line, and a state glyph. */
export function ExtensionRow({ icon, name, version, line, label, glyph, rating, selected, onSelect, query = "", skills }: ExtensionRowProps) {
  return (
    <li>
      <button
        type="button"
        data-extension-row=""
        aria-current={selected ? "true" : undefined}
        onClick={onSelect}
        className={cn(
          "flex w-full items-start gap-2.5 rounded-md px-2.5 py-2 text-left outline-none hover:bg-accent/50 focus-visible:ring-[3px] focus-visible:ring-ring/50",
          selected && "bg-secondary hover:bg-secondary",
        )}
      >
        <ExtensionIcon icon={icon} className="mt-0.5" />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex items-baseline gap-2">
            <span className="truncate text-sm font-medium">
              <Highlighted text={name} query={query} />
            </span>
            <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{version}</span>
            {rating && (
              <span title={rating.description} aria-label={rating.description} className="ml-auto shrink-0 text-xs text-muted-foreground tabular-nums">
                {rating.label}
              </span>
            )}
          </span>
          <span className="truncate text-xs text-muted-foreground">
            {label && <span className="text-foreground/70">{label} · </span>}
            <Highlighted text={line} query={query} />
          </span>
          {skills && (
            <span title={skills.title} className="truncate text-xs text-muted-foreground">
              {skills.text}
            </span>
          )}
        </span>
        {glyph && (
          <span role="img" aria-label={glyph.label} title={glyph.label} className="w-3 shrink-0 text-center text-xs leading-5 text-muted-foreground">
            {glyph.char}
          </span>
        )}
      </button>
    </li>
  );
}
