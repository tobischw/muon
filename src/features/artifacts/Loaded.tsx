import type { ReactNode } from "react";
import type { Load } from "@/hooks/use-load";
import { cn } from "@/lib/utils";

interface LoadedProps<T> {
  load: Load<T>;
  children: (data: T) => ReactNode;
  /** Shown instead of the raw error, which is kept in the tooltip. */
  failed?: string;
  className?: string;
}

/** Renders loaded data, or a quiet line while loading or after a failure. */
export function Loaded<T>({ load, children, failed = "Couldn't read this artifact.", className }: LoadedProps<T>) {
  if (load.status === "ready") return children(load.data);
  return (
    <p className={cn("p-4 text-sm text-muted-foreground", className)} title={load.status === "error" ? load.error : undefined}>
      {load.status === "loading" ? "Loading…" : failed}
    </p>
  );
}
