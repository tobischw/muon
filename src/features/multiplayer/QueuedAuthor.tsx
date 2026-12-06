import type { MemberId, ProjectId } from "@/lib/protocol";
import { authorName } from "./people";
import { useAuthor, useMultiplayerEnabled } from "./use-people";

/** "Ana · " before a waiting message someone else sent (ux §7). Nothing for yours. */
export function QueuedAuthor({ projectId, by }: { projectId: ProjectId; by: MemberId | undefined }) {
  const enabled = useMultiplayerEnabled();
  const author = useAuthor(projectId, by);
  if (!enabled || author.kind === "you") return null;
  return <>{authorName(author)} · </>;
}
