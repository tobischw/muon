import type { AgentState } from "@/store/agents";
import { RelativeTime } from "@/features/artifacts/RelativeTime";

/** How a thread got to Done, and when: "Done · 2d ago", "Archived automatically · 3h ago". */
export function DoneSince({ agent }: { agent: AgentState }) {
  return (
    <>
      {agent.archivedAutomatically ? "Archived automatically" : "Done"}
      {agent.archivedAt !== null && (
        <>
          {" · "}
          <RelativeTime at={agent.archivedAt} />
        </>
      )}
    </>
  );
}
