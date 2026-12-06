import { Plus, Search, X } from "lucide-react";

/**
 * The window's overlay title bar, as in src/app/TitleBar.tsx: traffic lights, a tab per
 * project (the open one with its waiting dot and running count) and search. Extensions and
 * Settings sit at the foot of the activity bar.
 */
export function TitleBar({ running }: { running: number }) {
  return (
    <div className="relative flex h-11 shrink-0 items-center gap-3 border-b pr-2 pl-20">
      <TrafficLights />
      <div className="flex min-w-0 items-center gap-0.5">
        <div className="flex h-7 shrink-0 items-center gap-2 rounded-md bg-accent pr-1 pl-2.5 text-sm">
          <span className="size-1.5 shrink-0 rounded-full bg-status-waiting" />
          <span className="font-medium">acme-shop</span>
          <span className="inline-flex items-center gap-1 rounded-full bg-status-working/15 px-1.5 text-[11px] text-status-working tabular-nums">
            <span className="size-1.5 animate-pulse-dot rounded-full bg-current" />
            {running}
          </span>
          <span className="grid size-5 place-items-center opacity-60">
            <X className="size-3" />
          </span>
        </div>
        <div className="hidden h-7 shrink-0 items-center rounded-md pr-3 pl-2.5 text-sm text-muted-foreground @2xl/window:flex">
          <span className="font-medium">storefront-api</span>
        </div>
        <span className="grid size-7 shrink-0 place-items-center text-muted-foreground">
          <Plus className="size-4" />
        </span>
      </div>
      <div className="min-w-6 flex-1" />
      <div className="hidden h-7 w-56 shrink-0 items-center gap-2 rounded-md border px-2.5 text-sm text-muted-foreground @3xl/window:flex">
        <Search className="size-3.5" />
        Search
        <span className="ml-auto font-mono text-[11px]">⌘K</span>
      </div>
    </div>
  );
}

/** macOS window controls, drawn: the app uses an overlay title bar and leaves room for them. */
function TrafficLights() {
  return (
    <div className="absolute top-1/2 left-4 flex -translate-y-1/2 gap-2">
      <span className="size-3 rounded-full bg-[#ff5f57]" />
      <span className="size-3 rounded-full bg-[#febc2e]" />
      <span className="size-3 rounded-full bg-[#28c840]" />
    </div>
  );
}
