import { ResizableSidebar, SidebarHeading } from "@/components/ResizableSidebar";
import { SearchField } from "@/components/search/SearchField";
import { ExtensionIcon } from "@/features/extensions/ExtensionIcon";
import { useExtensions } from "@/features/extensions/store";
import { cn } from "@/lib/utils";
import { categoryIcon } from "./category-icons";

export interface NavCategory {
  name: string;
  /** Settings in it (matching the search, while searching). Null for UI-only pages. */
  count: number | null;
  /** The heading it sits under, e.g. "Interface"; shown above the first category of each. */
  section: string;
  /** The extension whose settings these are; its icon stands for the category. */
  extensionId?: string | null;
}

const WIDTH = { min: 176, max: 400, initial: 224 };

interface CategoryNavProps {
  categories: NavCategory[];
  selected: string;
  onSelect: (name: string) => void;
  query: string;
  onQuery: (query: string) => void;
  /** How many settings and pages match, while searching. */
  matchCount: number | null;
}

/** The left column: search on top, then categories with their setting counts, under section headings. */
export function CategoryNav({ categories, selected, onSelect, query, onQuery, matchCount }: CategoryNavProps) {
  const searching = query.trim() !== "";
  return (
    <ResizableSidebar id="settings" label="Settings categories" limits={WIDTH} className="gap-3 overflow-y-auto p-3">
      <SearchField value={query} onChange={onQuery} label="Search settings" autoFocus count={matchCount} className="shrink-0" />
      <ul className="flex flex-col gap-px">
        {categories.map(({ name, count, section, extensionId }, index) => (
          <li key={name}>
            {section !== categories[index - 1]?.section && (
              <SidebarHeading className={index > 0 ? "pt-5" : "pt-2"}>{section}</SidebarHeading>
            )}
            <button
              type="button"
              aria-current={!searching && name === selected ? "page" : undefined}
              onClick={() => onSelect(name)}
              className={cn(
                "flex h-8 w-full items-center justify-between rounded-md px-2.5 text-left text-sm text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50",
                "aria-[current=page]:bg-secondary aria-[current=page]:text-foreground",
                searching && count === 0 && "opacity-40",
              )}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                <CategoryIcon name={name} extensionId={extensionId ?? null} />
                <span className="truncate">{name}</span>
              </span>
              {count !== null && <span className="text-xs tabular-nums opacity-70">{count}</span>}
            </button>
          </li>
        ))}
      </ul>
    </ResizableSidebar>
  );
}

function CategoryIcon({ name, extensionId }: { name: string; extensionId: string | null }) {
  const icon = useExtensions((s) => (extensionId ? (s.list?.extensions.find((e) => e.id === extensionId)?.icon ?? null) : null));
  if (extensionId) return <ExtensionIcon icon={icon} className="size-4 text-current" />;
  const Icon = categoryIcon(name);
  return <Icon aria-hidden className="size-4 shrink-0" />;
}
