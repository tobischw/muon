import { cn } from "@/lib/utils";
import { openPort } from "./actions";

interface PortLinksProps {
  ports: number[];
  /** Spell out `localhost:5173`, where there's room, instead of `:5173`. */
  host?: boolean;
  className?: string;
}

/** A process's announced ports as small links that open them in a browser tab (or the system browser, per the setting). */
export function PortLinks({ ports, host, className }: PortLinksProps) {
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
            openPort(port, { metaKey: e.metaKey });
          }}
          className="font-mono text-xs text-muted-foreground underline decoration-dotted underline-offset-2 hover:text-foreground"
        >
          {host && "localhost"}:{port}
        </button>
      ))}
    </span>
  );
}
