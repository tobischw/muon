import { useEffect, useRef } from "react";
import { ArrowUpDown, FolderSync, Loader2, Search, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { usePreferences, useSetting } from "@/features/preferences/store";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useFocus } from "@/store/focus";
import { autoGroupThreads, useFolders } from "./folders-store";
import { THREAD_SORT_OPTIONS, type ThreadSort } from "./thread-sort";
import { useThreadSearch, useThreadSort } from "./thread-view-store";

const AUTO_GROUP_KEY = "threads.autoGroup";

/** Auto-group menu: organize threads now, or toggle automatic grouping for new threads. */
export function AutoGroupMenu({ projectId }: { projectId: ProjectId }) {
  const grouping = useFolders((s) => s.grouping[projectId] === true);
  const autoGroup = useSetting<boolean>(AUTO_GROUP_KEY, false);
  const loadPrefs = usePreferences((s) => s.load);
  const setPref = usePreferences((s) => s.set);

  useEffect(() => {
    void loadPrefs();
  }, [loadPrefs]);

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Auto-group threads"
          title={autoGroup ? "Auto-group threads (automatic on)" : "Auto-group threads"}
          className={cn("relative text-muted-foreground", autoGroup && "text-foreground")}
        >
          {grouping ? <Loader2 className="size-4 animate-spin" /> : <FolderSync className="size-4" />}
          {autoGroup && !grouping && (
            <span aria-hidden className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-foreground" />
          )}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-60">
        <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">Auto-group</DropdownMenuLabel>
        <DropdownMenuItem disabled={grouping} onSelect={() => void autoGroupThreads(projectId)}>
          {grouping ? "Grouping threads…" : "Organize threads now"}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={autoGroup}
          onCheckedChange={(checked) => void setPref(AUTO_GROUP_KEY, checked === true)}
        >
          Group new threads automatically
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Direct search input and sort menu for the threads sidebar. */
export function ThreadSearchSortBar() {
  const query = useThreadSearch((s) => s.query);
  const setQuery = useThreadSearch((s) => s.setQuery);
  const sort = useThreadSort((s) => s.sort);
  const setSort = useThreadSort((s) => s.setSort);
  const inputRef = useRef<HTMLInputElement>(null);
  const focusRequest = useFocus((s) => (s.input?.target === "threadSearch" ? s.input.n : 0));

  useEffect(() => {
    if (focusRequest) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [focusRequest]);

  const activeSortLabel = THREAD_SORT_OPTIONS.find((o) => o.value === sort)?.label ?? "Newest";

  return (
    <div className="flex items-center gap-1 px-2 pb-2">
      <div className="relative min-w-0 flex-1">
        <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
        <Input
          ref={inputRef}
          aria-label="Search threads"
          placeholder="Search threads…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query) {
              e.stopPropagation();
              setQuery("");
            }
          }}
          className="h-8 pr-7 pl-8 text-sm"
        />
        {query && (
          <button
            type="button"
            aria-label="Clear search"
            onClick={() => {
              setQuery("");
              inputRef.current?.focus();
            }}
            className="absolute top-1/2 right-1.5 grid size-5 -translate-y-1/2 place-items-center rounded text-muted-foreground hover:text-foreground"
          >
            <X className="size-3.5" />
          </button>
        )}
      </div>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label={`Sort threads (${activeSortLabel})`}
            title={`Sort: ${activeSortLabel}`}
            className={cn("relative size-8 shrink-0 text-muted-foreground", sort !== "newest" && "text-foreground")}
          >
            <ArrowUpDown className="size-3.5" />
            {sort !== "newest" && (
              <span aria-hidden className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-foreground" />
            )}
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-44">
          <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">Sort by</DropdownMenuLabel>
          <DropdownMenuRadioGroup value={sort} onValueChange={(v) => setSort(v as ThreadSort)}>
            {THREAD_SORT_OPTIONS.map((option) => (
              <DropdownMenuRadioItem key={option.value} value={option.value}>
                {option.label}
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
