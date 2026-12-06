import type { MemberId, ProjectId } from "@/lib/protocol";
import { authorColor, authorName } from "./people";
import { PersonDot } from "./PersonAvatar";
import { useAuthor, useMultiplayerEnabled } from "./use-people";
import { usePictureOf } from "./use-picture";

/** Who sent a waiting message, above it, like a sent one's author (ux §7). Nothing for yours. */
export function QueuedAuthor({ projectId, by }: { projectId: ProjectId; by: MemberId | undefined }) {
  const enabled = useMultiplayerEnabled();
  const author = useAuthor(projectId, by);
  const pictureOf = usePictureOf(projectId);
  if (!enabled || author.kind === "you") return null;
  const color = authorColor(author);
  return (
    <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
      {color !== null && <PersonDot color={color} picture={author.kind === "person" ? pictureOf(author.member) : null} />}
      {authorName(author)}
    </span>
  );
}
