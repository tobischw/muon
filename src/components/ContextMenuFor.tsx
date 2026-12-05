import { Fragment, useState, type MouseEvent, type ReactElement } from "react";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { arrangeMenu, type MenuGroup, type MenuItem } from "@/lib/menu";
import { copyText } from "@/lib/os";

interface ContextMenuForProps {
  /** Built when the menu opens, so it reflects current state. Gets the right-clicked element. */
  items: (target: HTMLElement) => readonly MenuGroup[];
  /** One element that takes a ref and event props. */
  children: ReactElement;
}

/**
 * The app's right-click menu. Groups are ruled off, destructive items go last, and a
 * text selection inside the element adds Copy at the top. Nothing to show: no menu.
 */
export function ContextMenuFor({ items, children }: ContextMenuForProps) {
  const [groups, setGroups] = useState<MenuItem[][]>([]);

  const onContextMenu = (e: MouseEvent<HTMLElement>) => {
    const selection = selectionWithin(e.currentTarget);
    const lead = selection ? [{ label: "Copy", shortcut: "⌘C", onSelect: () => copyText(selection) }] : [];
    const next = arrangeMenu(items(e.currentTarget), lead);
    // Default prevented: the menu doesn't open.
    if (next.length === 0) e.preventDefault();
    else setGroups(next);
  };

  const inset = groups.some((group) => group.some((item) => item.icon));

  return (
    <ContextMenu>
      <ContextMenuTrigger asChild onContextMenu={onContextMenu}>
        {children}
      </ContextMenuTrigger>
      <ContextMenuContent className="min-w-48">
        {groups.map((group, i) => (
          <Fragment key={i}>
            {i > 0 && <ContextMenuSeparator />}
            {group.map((item) => (
              <Entry key={item.label} item={item} inset={inset} />
            ))}
          </Fragment>
        ))}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/**
 * One row. When any row in the menu has an icon, every row gets the same icon slot (an empty one
 * when it has none), so labels line up exactly whatever the row type.
 */
function Entry({ item, inset }: { item: MenuItem; inset: boolean }) {
  const Icon = item.icon;
  const lead = Icon ? <Icon /> : inset ? <span aria-hidden className="size-4 shrink-0" /> : null;
  if (item.submenu) {
    const subInset = item.submenu.some((sub) => sub.icon);
    return (
      <ContextMenuSub>
        <ContextMenuSubTrigger disabled={item.disabled} className="gap-2">
          {lead}
          {item.label}
        </ContextMenuSubTrigger>
        <ContextMenuSubContent className="max-h-80 min-w-44 overflow-y-auto">
          {/* Labels can repeat here (two folders with one name). */}
          {item.submenu.map((sub, i) => (
            <Entry key={i} item={sub} inset={subInset} />
          ))}
        </ContextMenuSubContent>
      </ContextMenuSub>
    );
  }
  return (
    <ContextMenuItem onSelect={item.onSelect} disabled={item.disabled} variant={item.destructive ? "destructive" : "default"}>
      {lead}
      {item.label}
      {item.shortcut && <ContextMenuShortcut>{item.shortcut}</ContextMenuShortcut>}
    </ContextMenuItem>
  );
}

function selectionWithin(el: HTMLElement): string {
  const selection = window.getSelection();
  return selection && !selection.isCollapsed && selection.containsNode(el, true) ? selection.toString() : "";
}
