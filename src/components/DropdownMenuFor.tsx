import { Fragment, useState, type ReactElement } from "react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { arrangeMenu, type MenuGroup, type MenuItem } from "@/lib/menu";

interface DropdownMenuForProps {
  /** Built when the menu opens, so it reflects current state. */
  items: () => readonly MenuGroup[];
  /** The trigger: one element that takes a ref and event props. */
  children: ReactElement;
  align?: "start" | "end";
}

/** The app's menu (see ContextMenuFor) opened from a button instead of a right-click. */
export function DropdownMenuFor({ items, children, align = "end" }: DropdownMenuForProps) {
  const [groups, setGroups] = useState<MenuItem[][]>([]);
  const inset = groups.some((group) => group.some((item) => item.icon));

  return (
    <DropdownMenu onOpenChange={(open) => open && setGroups(arrangeMenu(items()))}>
      <DropdownMenuTrigger asChild>{children}</DropdownMenuTrigger>
      <DropdownMenuContent align={align} className="min-w-48">
        {groups.map((group, i) => (
          <Fragment key={i}>
            {i > 0 && <DropdownMenuSeparator />}
            {group.map((item) => (
              <Entry key={item.label} item={item} inset={inset} />
            ))}
          </Fragment>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** One row; every row keeps an icon slot when any row has an icon, so labels line up. */
function Entry({ item, inset }: { item: MenuItem; inset: boolean }) {
  const Icon = item.icon;
  const lead = Icon ? <Icon /> : inset ? <span aria-hidden className="size-4 shrink-0" /> : null;
  if (item.submenu) {
    const subInset = item.submenu.some((sub) => sub.icon);
    return (
      <DropdownMenuSub>
        <DropdownMenuSubTrigger disabled={item.disabled} className="gap-2">
          {lead}
          {item.label}
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent className="max-h-80 min-w-44 overflow-y-auto">
          {/* Labels can repeat here (two folders with one name). */}
          {item.submenu.map((sub, i) => (
            <Entry key={i} item={sub} inset={subInset} />
          ))}
        </DropdownMenuSubContent>
      </DropdownMenuSub>
    );
  }
  return (
    <DropdownMenuItem onSelect={item.onSelect} disabled={item.disabled} variant={item.destructive ? "destructive" : "default"}>
      {lead}
      {item.label}
      {item.shortcut && <DropdownMenuShortcut>{item.shortcut}</DropdownMenuShortcut>}
    </DropdownMenuItem>
  );
}
