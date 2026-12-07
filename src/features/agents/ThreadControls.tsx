import { useEffect } from "react";
import { ArrowUpDown, Check, Folder, FolderPlus, FolderSync, Loader2, Search } from "lucide-react";
import { Collapse } from "@/components/Collapse";
import { SearchField } from "@/components/search/SearchField";
import { SEARCH_FIELD_BUTTON } from "@/components/search/styles";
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
import { autoGroupThreads, newFolder, useFolderAccess, useFolders } from "./folders-store";
import { THREAD_SORT_OPTIONS, type ThreadSort } from "./thread-sort";
import { useThreadSearch, useThreadSort } from "./thread-view-store";

const AUTO_GROUP_KEY = "threads.autoGroup";

/**
 * The folders menu: a new folder, grouping threads into folders now, and grouping new threads
 * automatically. In a project someone shares with you, its host groups them, and those who may only
 * look see no menu.
 */
export function FoldersMenu({ projectId }: { projectId: ProjectId }) {
  const access = useFolderAccess(projectId);
  const grouping = useFolders((s) => s.grouping[projectId] === true);
  const autoGroup = useSetting<boolean>(AUTO_GROUP_KEY, true);
  const loadPrefs = usePreferences((s) => s.load);
  const setPref = usePreferences((s) => s.set);

  useEffect(() => {
    void loadPrefs();
  }, [loadPrefs]);

  if (!access.edit) return null;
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
        {access.group && (
          <>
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
          </>
        )}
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
  const matches = useThreadSearch((s) => s.matches);
  const setQuery = useThreadSearch((s) => s.setQuery);
  const setOpen = useThreadSearch((s) => s.setOpen);
  const sort = useThreadSort((s) => s.sort);
  const setSort = useThreadSort((s) => s.setSort);
  const focusRequest = useFocus((s) => (s.input?.target === "threadSearch" ? s.input.n : 0));
  const activeSortLabel = THREAD_SORT_OPTIONS.find((o) => o.value === sort)?.label ?? "Newest";

  return (
    <SearchField
      value={query}
      onChange={setQuery}
      label="Search threads"
      placeholder="Search threads"
      // The row mounts when opened, so it takes focus then, and again on each request.
      autoFocus
      focusRequest={focusRequest}
      // Escape on an empty field hides the row.
      onLeave={() => setOpen(false)}
      count={query.trim() ? matches : null}
      className="mx-2 mb-2"
      trailing={
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`Sort threads (${activeSortLabel})`}
            title={`Sort: ${activeSortLabel}`}
            className={cn(SEARCH_FIELD_BUTTON, sort !== "newest" && "text-foreground")}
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
      }
    />
  );
}
