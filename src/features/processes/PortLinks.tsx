import { cn } from "@/lib/utils";
import { openPort } from "./actions";

/** A process's announced ports as small links that open them in the browser. */
export function PortLinks({ ports, className }: { ports: number[]; className?: string }) {
  if (ports.length === 0) return null;
  return (
    <span className={cn("flex shrink-0 items-center gap-1.5", className)}>
      {ports.map((port) => (
        <button
          key={port}
          type="button"
          title={`Open localhost:${port}`}
          onClick={(e) => {
            e.stopPropagation();
            openPort(port);
          }}
          className="font-mono text-xs text-muted-foreground underline decoration-dotted underline-offset-2 hover:text-foreground"
        >
          :{port}
        </button>
      ))}
    </span>
  );
}
