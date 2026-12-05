import { CodeSearch } from "@/features/inspector/files/CodeSearch";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function SearchPanel({ params }: PanelProps<"search">) {
  const threadId = useThreadFor(params.threadId);
  if (!threadId) return <PanelMessage>Open a thread to search its code.</PanelMessage>;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <CodeSearch agentId={threadId} />
    </div>
  );
}
