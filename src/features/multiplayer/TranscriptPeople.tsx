import type { AgentId, MemberId, ProjectId } from "@/lib/protocol";
import { NoticeRow } from "@/features/chat/items/NoticeRow";
import { useAgents } from "@/store/agents-store";
import { authorColor, authorName, authorOf, possessive } from "./people";
import { sharedNoticeText, type SharedNoticeItem } from "./notices";
import { PersonAvatar, PersonDot } from "./PersonAvatar";
import { useAuthor, useMultiplayerEnabled, useSharedProject, useShowsAuthors, useYou } from "./use-people";
import { usePictureOf } from "./use-picture";

const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/** Who wrote a message, above it, once a second person has written in the thread (ux §7). */
export function MessageAuthor({ projectId, agentId, by }: { projectId: ProjectId; agentId: AgentId; by: MemberId | undefined }) {
  const enabled = useMultiplayerEnabled();
  const several = useShowsAuthors(agentId);
  const author = useAuthor(projectId, by);
  const pictureOf = usePictureOf(projectId);
  if (!enabled || !several) return null;
  const color = authorColor(author);
  return (
    <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
      {color !== null && <PersonDot color={color} picture={author.kind === "person" ? pictureOf(author.member) : null} />}
      {authorName(author)}
    </span>
  );
}

/** The small avatar that starts a turn which ran in someone else's Muon, on their account (ux §7). */
export function TurnLoopAvatar({ projectId, agentId, turn }: { projectId: ProjectId; agentId: AgentId; turn: number }) {
  const enabled = useMultiplayerEnabled();
  const loop = useAgents((s) => s.agents[agentId]?.loops[turn]);
  const you = useYou(projectId);
  const author = useAuthor(projectId, loop);
  const pictureOf = usePictureOf(projectId);
  if (!enabled || loop === undefined || loop === you || author.kind !== "person") return null;
  const name = authorName(author);
  return (
    <PersonAvatar
      name={name}
      color={author.member.color}
      picture={pictureOf(author.member)}
      title={`Ran in ${possessive(name)} Muon`}
      className="mt-3 self-start"
    />
  );
}

/** A shared thread's one-line notices: pauses, takeovers, budget waits, missed runs. */
export function SharedNotice({ projectId, agentId, item }: { projectId: ProjectId; agentId: AgentId; item: SharedNoticeItem }) {
  const payer = useAgents((s) => s.agents[agentId]?.schedule?.payer);
  const you = useYou(projectId);
  const project = useSharedProject(projectId);
  const nameOf = (member: MemberId | undefined) => authorName(authorOf(member, you, project));
  return <NoticeRow message={sharedNoticeText(item, nameOf, time, payer)} />;
}
