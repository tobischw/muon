import { useEffect, useRef } from "react";
import { ArrowUpDown, Check, Folder, FolderPlus, FolderSync, Loader2, Search, X } from "lucide-react";
import { Collapse } from "@/components/Collapse";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { usePreferences, useSetting } from "@/features/preferences/store";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useFocus } from "@/store/focus";
import { autoGroupThreads, newFolder, useFolders } from "./folders-store";
import { THREAD_SORT_OPTIONS, type ThreadSort } from "./thread-sort";
import { useThreadSearch, useThreadSort } from "./thread-view-store";

const AUTO_GROUP_KEY = "threads.autoGroup";

/** The folders menu: a new folder, grouping threads into folders now, and grouping new threads automatically. */
export function FoldersMenu({ projectId }: { projectId: ProjectId }) {
  const grouping = useFolders((s) => s.grouping[projectId] === true);
  const autoGroup = useSetting<boolean>(AUTO_GROUP_KEY, true);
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
          aria-label="Folders"
          title={grouping ? "Grouping threads…" : "Folders"}
          className="size-8 text-muted-foreground data-[state=open]:bg-accent data-[state=open]:text-foreground"
        >
          {grouping ? <Loader2 className="size-4 animate-spin" /> : <Folder className="size-4" />}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-72">
        <DropdownMenuItem onSelect={() => void newFolder(projectId)}>
          <FolderPlus />
          New folder
        </DropdownMenuItem>
        <DropdownMenuItem disabled={grouping} onSelect={() => void autoGroupThreads(projectId)}>
          {grouping ? <Loader2 className="animate-spin" /> : <FolderSync />}
          {grouping ? "Grouping threads…" : "Group threads into folders now"}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        {/* A plain item with a trailing check, so both rows line up. Keeps the menu open to show the change. */}
        <DropdownMenuItem
          role="menuitemcheckbox"
          aria-checked={autoGroup}
          onSelect={(e) => {
            e.preventDefault();
            void setPref(AUTO_GROUP_KEY, !autoGroup);
          }}
        >
          <span className="size-4" aria-hidden />
          <span className="flex-1">Group new threads automatically</span>
          <Check className={cn("size-4", !autoGroup && "invisible")} aria-hidden />
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The header's search button: opens the search row, and marks a filter or non-default sort. */
export function ThreadSearchToggle() {
  const open = useThreadSearch((s) => s.open || s.query !== "");
  const setOpen = useThreadSearch((s) => s.setOpen);
  const sorted = useThreadSort((s) => s.sort !== "newest");
  const focusRequest = useFocus((s) => (s.input?.target === "threadSearch" ? s.input.n : 0));

  // ⌘K "Search threads" and the like open the row; the input focuses itself when it mounts.
  useEffect(() => {
    if (focusRequest) setOpen(true);
  }, [focusRequest, setOpen]);

  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label="Search threads"
      aria-expanded={open}
      title="Search threads"
      onClick={() => setOpen(!open)}
      className={cn("relative size-8 text-muted-foreground", open && "bg-accent text-foreground")}
    >
      <Search className="size-4" />
      {sorted && !open && <span aria-hidden className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-foreground" />}
    </Button>
  );
}

/** The search row: shown from the header's search button, with the sort menu beside it. */
export function ThreadSearchSortBar() {
  const shown = useThreadSearch((s) => s.open || s.query !== "");
  return (
    <Collapse open={shown}>
      <SearchRow />
    </Collapse>
  );
}

function SearchRow() {
  const query = useThreadSearch((s) => s.query);
  const setQuery = useThreadSearch((s) => s.setQuery);
  const setOpen = useThreadSearch((s) => s.setOpen);
  const sort = useThreadSort((s) => s.sort);
  const setSort = useThreadSort((s) => s.setSort);
  const inputRef = useRef<HTMLInputElement>(null);
  const focusRequest = useFocus((s) => (s.input?.target === "threadSearch" ? s.input.n : 0));

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [focusRequest]);

  const activeSortLabel = THREAD_SORT_OPTIONS.find((o) => o.value === sort)?.label ?? "Newest";

  return (
    // One quiet field: no border or focus ring, the sort menu inside it on the right.
    <div className="mx-2 mb-2 flex h-8 items-center gap-1.5 rounded-md bg-muted/60 pr-1 pl-2.5 focus-within:bg-muted">
      <Search aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
      <input
        ref={inputRef}
        aria-label="Search threads"
        placeholder="Search threads"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Escape") return;
          e.stopPropagation();
          // First Escape clears; the next hides the row.
          if (query) setQuery("");
          else setOpen(false);
        }}
        className="h-full min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
      />
      {query && (
        <button
          type="button"
          aria-label="Clear search"
          onClick={() => {
            setQuery("");
            inputRef.current?.focus();
          }}
          className="grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:text-foreground"
        >
          <X className="size-3.5" />
        </button>
      )}
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label={`Sort threads (${activeSortLabel})`}
          title={`Sort: ${activeSortLabel}`}
          className={cn(
            "grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:text-foreground",
            sort !== "newest" && "text-foreground",
          )}
        >
          <ArrowUpDown className="size-3.5" />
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
