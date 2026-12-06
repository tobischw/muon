import { BookOpen, FolderTree, GitCompare, ListTree, Package, Puzzle, Search, Settings, Terminal, type LucideIcon } from "lucide-react";
import clsx from "clsx";
import { BADGE_TONE, type Badge } from "./look";

interface View {
  icon: LucideIcon;
  badge?: Badge;
}

/**
 * The strip of views at the left of a project's dock (src/features/workspace/sidebar/ActivityBar.tsx):
 * Threads shown in the sidebar, the other default views, their status badges, and Extensions and
 * Settings fixed at the foot.
 */
export function ActivityBar({ waiting, changed, processes }: { waiting: number; changed: number; processes: number }) {
  const views: View[] = [
    { icon: ListTree, badge: waiting > 0 ? { count: waiting, tone: "waiting" } : undefined },
    { icon: FolderTree },
    { icon: Search },
    { icon: GitCompare, badge: changed > 0 ? { count: changed, tone: "idle" } : undefined },
    { icon: Package },
    { icon: Terminal, badge: processes > 0 ? { count: processes, tone: "working" } : undefined },
    { icon: BookOpen },
  ];
  return (
    <div className="flex h-full w-14 shrink-0 flex-col items-center gap-2.5 py-2.5">
      {views.map((view, i) => (
        <BarButton key={i} icon={view.icon} badge={view.badge} active={i === 0} />
      ))}
      <div className="mt-auto flex flex-col items-center gap-2">
        <BarButton icon={Puzzle} />
        <BarButton icon={Settings} />
      </div>
    </div>
  );
}

function BarButton({ icon: Icon, badge, active }: { icon: LucideIcon; badge?: Badge; active?: boolean }) {
  return (
    <span
      className={clsx(
        "relative grid size-8 shrink-0 place-items-center rounded-[10px]",
        active ? "bg-background text-foreground ring-1 ring-border" : "text-muted-foreground",
      )}
    >
      <Icon className="size-[18px]" />
      {badge && (
        <span
          key={badge.count}
          className={clsx(
            "absolute -right-1.5 -bottom-1 grid h-4 min-w-4 animate-fade-in place-items-center rounded-full px-1 text-[10px] leading-none font-medium text-background tabular-nums ring-2 ring-background",
            BADGE_TONE[badge.tone],
          )}
        >
          {badge.count}
        </span>
      )}
    </span>
  );
}
