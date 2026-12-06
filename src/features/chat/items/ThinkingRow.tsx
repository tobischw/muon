import { Brain, Clock } from "lucide-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { copyText } from "@/lib/os";
import { cn } from "@/lib/utils";
import { timeLabel } from "../sent-at";
import { Expandable } from "./Expandable";
import { Markdown } from "./Markdown";
import { thinkingPreview } from "./thinking-preview";

export function ThinkingRow({ text, at, live = false }: { text: string; at?: number; live?: boolean }) {
  const preview = thinkingPreview(text, live);
  const menu = () => [
    [at !== undefined && { label: timeLabel("Thought", at), icon: Clock, disabled: true }],
    [{ label: "Copy thinking", onSelect: () => copyText(text) }],
  ];
  return (
    <ContextMenuFor items={menu}>
      <div>
        <Expandable
          header={
            <>
              {/* Top-aligned: the preview wraps over a few lines. */}
              <Brain className={cn("mt-[3px] size-4 shrink-0 self-start", live && "text-status-working animate-pulse-dot")} />
              <span className={cn("line-clamp-3 min-w-0 py-0.5 break-words italic", live && "shimmer-text")}>{preview}</span>
            </>
          }
          body={
            <div className="min-w-0 text-muted-foreground [&_.markdown]:text-sm">
              <Markdown text={text} />
            </div>
          }
        />
      </div>
    </ContextMenuFor>
  );
}
