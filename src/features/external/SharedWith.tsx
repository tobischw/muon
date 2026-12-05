import { toast } from "sonner";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";
import type { AgentId, ExternalAgentSummary, FileAccess, Participant } from "@/lib/protocol";
import { saveFilePolicy } from "./file-policy";
import { ACCESS_LABEL, accessChoices, policySummary, withAccess, withoutGlob } from "./files";
import { listNames } from "./mentions";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { setExternalAgentEnabled, useExternalAgents } from "./store";

interface SharedWithProps {
  threadId: AgentId;
  projectId: string;
  participants: readonly Participant[];
}

/**
 * Who a thread is shared with, as small avatars in its tab bar. The menu says what each gets
 * (conversation and files), changes their file access in this project, and stops sharing. An agent
 * turned off in Settings stays listed, dimmed, with a way to turn it back on.
 */
export function SharedWith({ threadId, projectId, participants }: SharedWithProps) {
  const agents = useExternalAgents(projectId);
  if (participants.length === 0) return null;
  const isOff = (id: string) => agents.find((a) => a.id === id)?.enabled === false;
  const label = `Shared with ${listNames(participants.map((p) => p.name))}`;
  const stop = (participant: Participant) =>
    api
      .removeParticipant(threadId, participant.id)
      .catch((err) => toast.error("Couldn't stop sharing", { description: String(err) }));

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={label}
        title={label}
        className="flex h-6 items-center rounded px-1 text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <span className="flex -space-x-1.5">
          {participants.slice(0, 3).map((p) => (
            <ParticipantAvatar
              key={p.id}
              name={p.name}
              icon={p.icon}
              className={cn("size-4 ring-2 ring-background", isOff(p.id) && "opacity-50")}
            />
          ))}
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-72">
        <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">{label}</DropdownMenuLabel>
        {participants.map((p) => {
          const agent = agents.find((a) => a.id === p.id);
          const sinceLast = agent?.share === "sinceLastMention";
          if (agent && !agent.enabled) {
            return (
              <div key={p.id}>
                <div className="flex items-center gap-2.5 px-2 py-1.5">
                  <ParticipantAvatar name={p.name} icon={p.icon} className="size-5 opacity-50" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm text-muted-foreground">{p.name}</div>
                    <div className="truncate text-xs text-muted-foreground">Off · can't be mentioned</div>
                  </div>
                </div>
                <DropdownMenuItem onSelect={() => void setExternalAgentEnabled(p.id, true)}>Turn on {p.name}</DropdownMenuItem>
              </div>
            );
          }
          return (
            <div key={p.id}>
              <div className="flex items-center gap-2.5 px-2 py-1.5">
                <ParticipantAvatar name={p.name} icon={p.icon} className="size-5" />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm">{p.name}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {p.source} · {sinceLast ? "gets what's new since its last reply" : "gets the whole conversation"}
                  </div>
                  {agent && <div className="truncate text-xs text-muted-foreground">{policySummary(agent.files)}</div>}
                </div>
              </div>
              {agent && <FileAccessItems projectId={projectId} agent={agent} />}
            </div>
          );
        })}
        <DropdownMenuSeparator />
        {participants.map((p) => (
          <DropdownMenuItem key={p.id} onSelect={() => void stop(p)}>
            Stop sharing with {p.name}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The agent's file access in this project, and its "Always allow" globs to revoke. */
function FileAccessItems({ projectId, agent }: { projectId: string; agent: ExternalAgentSummary }) {
  const policy = agent.files;
  return (
    <>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger className="text-sm">Files: {ACCESS_LABEL[policy.access]}</DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup
            value={policy.access}
            onValueChange={(access) => void saveFilePolicy(projectId, agent.id, withAccess(policy, access as FileAccess))}
          >
            {accessChoices(policy).map((access) => (
              <DropdownMenuRadioItem key={access} value={access}>
                {ACCESS_LABEL[access]}
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      {policy.userGlobs.map((glob) => (
        <DropdownMenuItem key={glob} onSelect={() => void saveFilePolicy(projectId, agent.id, withoutGlob(policy, glob))}>
          Stop always allowing <code className="font-mono text-xs">{glob}</code>
        </DropdownMenuItem>
      ))}
    </>
  );
}
