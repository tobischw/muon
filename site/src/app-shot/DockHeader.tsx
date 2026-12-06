import { X } from "lucide-react";
import type { ReactNode } from "react";
import clsx from "clsx";

interface DockHeaderProps {
  /** Kind icon or agent status glyph. */
  lead: ReactNode;
  title: string;
  /** The focused group's visible tab is underlined. */
  focused?: boolean;
  /** The sidebar keeps only its front view's tab, as a plain title. */
  sidebar?: boolean;
  /** A hairline sweep under a running thread's tab. */
  running?: boolean;
  /** Buttons right after the tab, like New thread. */
  after?: ReactNode;
  /** Buttons at the strip's right end. */
  actions?: ReactNode;
}

/**
 * A dock card's tab strip, styled as dock-theme.css styles dockview: 36px, 13px type, one tab
 * (the app shows each group's others behind it; the shot keeps the one in front).
 */
export function DockHeader({ lead, title, focused, sidebar, running, after, actions }: DockHeaderProps) {
  return (
    <div className="flex h-9 shrink-0 items-center overflow-hidden border-b">
      <div
        className={clsx(
          "relative flex h-full min-w-0 items-center gap-2 pr-1 pl-5 text-[13px]",
          sidebar && "font-medium",
          focused && "shadow-[inset_0_-1.5px_0_var(--foreground)]",
        )}
      >
        {lead}
        <span className="truncate">{title}</span>
        <span className="-ml-1 grid size-5 shrink-0 place-items-center opacity-60">
          <X className="size-3" />
        </span>
        {running && <span className="activity-bar pointer-events-none absolute inset-x-0 bottom-0 h-px" />}
      </div>
      {after}
      <div className="ml-auto flex shrink-0 items-center gap-0.5 pr-1.5 text-muted-foreground">{actions}</div>
    </div>
  );
}

/** A 28px icon button in a header. */
export function HeaderIcon({ children }: { children: ReactNode }) {
  return <span className="grid h-7 min-w-7 shrink-0 place-items-center px-1 text-muted-foreground">{children}</span>;
}
