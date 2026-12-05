// Context menu entries, and the one ordering every menu follows.
import type { LucideIcon } from "lucide-react";

export interface MenuItem {
  label: string;
  /** Not called for an item with a `submenu`. */
  onSelect?: () => void;
  /** Opens a nested menu of these items instead of selecting. */
  submenu?: readonly MenuItem[];
  icon?: LucideIcon;
  /** Shown only where a real shortcut does the same thing. */
  shortcut?: string;
  disabled?: boolean;
  /** Destructive items always go last, in a group of their own. */
  destructive?: boolean;
}

/** Items shown together, ruled off from the next group. Falsy entries are skipped so conditions read inline. */
export type MenuGroup = readonly (MenuItem | false | null | undefined)[];

/**
 * Drops skipped entries and empty groups, puts `lead` (e.g. Copy for a text selection) first
 * and destructive items last.
 */
export function arrangeMenu(groups: readonly MenuGroup[], lead: readonly MenuItem[] = []): MenuItem[][] {
  const items = groups.map((group) => group.filter((item): item is MenuItem => Boolean(item)));
  const safe = items.map((group) => group.filter((item) => !item.destructive));
  const destructive = items.flat().filter((item) => item.destructive);
  return [[...lead], ...safe, destructive].filter((group) => group.length > 0);
}
