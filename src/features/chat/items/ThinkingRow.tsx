import { Brain, Clock } from "lucide-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { copyText } from "@/lib/os";
import { cn } from "@/lib/utils";
import { timeLabel } from "../sent-at";
import { Expandable } from "./Expandable";
import { Markdown } from "./Markdown";
import { previewIsWhole, thinkingPreview } from "./thinking-preview";

export function ThinkingRow({ text, at, live = false }: { text: string; at?: number; live?: boolean }) {
  // Reasoning a model keeps to itself (progress updates shown instead) comes back empty.
  if (!text.trim()) return null;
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
              <Brain className={cn("size-4 shrink-0", live && "text-status-working animate-pulse-dot")} />
              {/* One line, like the steps around it; the whole thought opens below. */}
              <span className={cn("min-w-0 truncate italic", live && "shimmer-text")}>{preview}</span>
            </>
          }
          body={
            previewIsWhole(text) ? undefined : (
              <div className="min-w-0 text-muted-foreground [&_.markdown]:text-sm">
                <Markdown text={text} />
              </div>
            )
          }
        />
      </div>
    </ContextMenuFor>
  );
}
