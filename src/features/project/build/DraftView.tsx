import { useStickToBottom } from "@/hooks/use-stick-to-bottom";
import { Markdown } from "@/features/chat/items/Markdown";
import "../context-build.css";

/** The document as the agent writes it, with a soft caret, following the end while you're there. */
export function DraftView({ text }: { text: string }) {
  const scroller = useStickToBottom<HTMLDivElement>(text.length);
  return (
    <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto">
      <div className="context-draft px-4 py-3 [&_.markdown]:text-sm" aria-busy="true">
        <Markdown text={text} />
      </div>
    </div>
  );
}
