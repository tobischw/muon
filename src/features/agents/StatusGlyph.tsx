import { Check, CircleSlash, Pause, X } from "lucide-react";
import type { AgentStatus } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { glyphTint, STATUS_LABEL, STATUS_TEXT } from "./status";

interface StatusGlyphProps {
  status: AgentStatus;
  /** The agent's color index: neutral states take it, so one glyph shows both status and agent. */
  agentColor?: number;
  className?: string;
}

/** A 14px shape per status, so state reads even without color. A new shape fades in. */
export function StatusGlyph({ status, agentColor, className }: StatusGlyphProps) {
  const tint = glyphTint(status, agentColor);
  return (
    <span
      // Thinking and working share a shape: switching between them doesn't restart the pulse.
      key={status === "thinking" ? "working" : status}
      role="img"
      aria-label={STATUS_LABEL[status]}
      className={cn(
        "grid size-3.5 shrink-0 animate-fade-in place-items-center transition-colors",
        tint === null && STATUS_TEXT[status],
        className,
      )}
      style={tint === null ? undefined : { color: tint }}
    >
      <Shape status={status} />
    </span>
  );
}

function Shape({ status }: { status: AgentStatus }) {
  switch (status) {
    case "thinking":
    case "working":
      return <span className="size-2 rounded-full bg-current animate-pulse-dot" />;
    case "waiting":
      return <span className="size-1.5 rounded-full bg-current ring-[1.5px] ring-current ring-offset-[1.5px] ring-offset-background" />;
    case "idle":
      return <span className="size-2 rounded-full border-[1.5px] border-current" />;
    case "done":
      return <Check className="size-3.5" strokeWidth={2.5} />;
    case "failed":
      return <X className="size-3.5" strokeWidth={2.5} />;
    case "cancelled":
      return <CircleSlash className="size-3" strokeWidth={2.25} />;
    case "interrupted":
      return <Pause className="size-3" strokeWidth={2.5} />;
  }
}
