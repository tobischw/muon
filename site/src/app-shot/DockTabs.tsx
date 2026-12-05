import { X } from "lucide-react";
import type { ReactNode } from "react";
import clsx from "clsx";

interface DockTab {
  label: string;
  /** Kind icon or agent status glyph. */
  lead: ReactNode;
  visible?: boolean;
}

/**
 * A dock group's tab strip, styled as dock-theme.css styles dockview: 36px, 13px type, the
 * visible tab underlined only in the focused group.
 */
export function DockTabs({ tabs, focused }: { tabs: readonly DockTab[]; focused?: boolean }) {
  return (
    <div className="flex h-9 shrink-0 overflow-hidden border-b">
      {tabs.map((tab) => (
        <div
          key={tab.label}
          className={clsx(
            "flex h-full shrink-0 items-center gap-2 pr-1 pl-5 text-[13px]",
            tab.visible ? "text-foreground" : "text-muted-foreground",
            tab.visible && focused && "shadow-[inset_0_-1.5px_0_var(--foreground)]",
          )}
        >
          {tab.lead}
          <span className="max-w-48 truncate">{tab.label}</span>
          <span className={clsx("-ml-1 grid size-5 shrink-0 place-items-center", tab.visible ? "opacity-60" : "opacity-0")}>
            <X className="size-3" />
          </span>
        </div>
      ))}
    </div>
  );
}
