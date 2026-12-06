// The search field's look, shared with what only looks like one (the title bar's ⌘K button) and
// with buttons placed inside it (filter and sort menus).

/** One quiet field: no border, a slightly darker surface while focused. */
export const SEARCH_FIELD = "flex h-8 min-w-0 items-center gap-1.5 rounded-md bg-muted/60 pr-1 pl-2.5 text-sm focus-within:bg-muted";

export const SEARCH_ICON = "size-3.5 shrink-0 text-muted-foreground";

/** A small icon button inside the field: clear, a filter menu, a toggle (pressed shows darker). */
export const SEARCH_FIELD_BUTTON =
  "grid size-6 shrink-0 place-items-center rounded text-muted-foreground hover:text-foreground disabled:pointer-events-none disabled:opacity-40 aria-pressed:bg-foreground/10 aria-pressed:text-foreground data-[state=open]:text-foreground";

/** A shortcut hint at the end of an empty field. */
export const SEARCH_KBD = "shrink-0 px-1 font-mono text-[11px] text-muted-foreground";

/** A matched run inside a result. */
export const MATCH_MARK = "rounded-[2px] bg-foreground/15 text-foreground";
