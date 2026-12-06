import { useMemo } from "react";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { authorColor, authorName, authorOf } from "./people";
import { pictureUrl } from "./avatar";
import { PersonDot } from "./PersonAvatar";
import { participantsOf } from "./participants";
import { useComputer, useMultiplayerEnabled, useSharedProject, useYou } from "./use-people";

/**
 * Who's taking part in a shared thread, online or not: everyone who has written in it or run one
 * of its turns (ux §7). A row of the thread's hover card; nothing outside shared projects.
 */
export function ThreadParticipants({ agentId }: { agentId: AgentId }) {
  const enabled = useMultiplayerEnabled();
  const agent = useAgents((s) => s.agents[agentId]);
  const projectId = agent?.info.projectId;
  const computer = useComputer(projectId);
  const project = useSharedProject(projectId);
  const you = useYou(projectId);
  const owner = useMemo(() => project && Object.values(project.members).find((m) => m.role === "owner")?.id, [project]);
  const people = useMemo(() => (agent ? participantsOf(agent, owner) : []), [agent, owner]);
  if (!enabled || !computer || people.length === 0) return null;
  return (
    <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1 border-t pt-3 text-xs">
      <span className="text-muted-foreground">People</span>
      {people.map((member) => {
        const author = authorOf(member, you, project);
        const color = authorColor(author);
        return (
          <span key={member} className="flex items-center gap-1.5">
            {color !== null && <PersonDot color={color} picture={author.kind === "person" ? pictureUrl(computer.runner.id, author.member.avatar) : null} />}
            {authorName(author)}
          </span>
        );
      })}
    </div>
  );
}
