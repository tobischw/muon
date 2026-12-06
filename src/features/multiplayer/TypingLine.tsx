import type { AgentId, ProjectId } from "@/lib/protocol";
import { typingLine } from "./presence";
import { useLookingAt } from "./use-presence";

/** "Ana is typing", one muted line at the bottom of a thread's transcript (ux §6). */
export function TypingLine({ projectId, threadId }: { projectId: ProjectId; threadId: AgentId }) {
  const looking = useLookingAt(projectId, threadId);
  const line = typingLine(looking.filter(({ person }) => person.typing === threadId).map(({ member }) => member.label));
  if (!line) return null;
  return <p className="text-xs text-muted-foreground">{line}</p>;
}
