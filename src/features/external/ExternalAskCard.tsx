import { ShieldCheck, ShieldX } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { PermissionDecision, PermissionRequest, ExternalAskRequest } from "@/lib/protocol";
import { askCardLines, askDecisionLine } from "./agent-contact";
import { ParticipantAvatar } from "./ParticipantAvatar";

interface ExternalAskCardProps {
  request: PermissionRequest;
  ask: ExternalAskRequest;
  decision: PermissionDecision | null;
  pending: boolean;
}

/**
 * Before an agent asks an external agent on its own: who asks whom, the message, what goes along,
 * then Allow once, Always allow (this agent, in this project) or Deny. The thread's permission
 * mode never answers it, so there's no Auto-allow here.
 */
export function ExternalAskCard({ request, ask, decision, pending }: ExternalAskCardProps) {
  if (!pending) {
    const Icon = decision === "deny" || decision === null ? ShieldX : ShieldCheck;
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-sm text-muted-foreground">
        <Icon className="size-4 shrink-0" />
        <span className="truncate">{askDecisionLine(ask, decision)}</span>
      </div>
    );
  }
  const decide = (d: PermissionDecision) =>
    api.resolvePermission(request.id, d).catch((err) => toast.error("Couldn't send your answer", { description: String(err) }));

  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-start gap-2.5">
        <ParticipantAvatar name={ask.name} icon={ask.icon} className="mt-0.5 size-5" />
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="font-medium">{request.title}</div>
          <p className="selectable text-sm whitespace-pre-wrap">{ask.message}</p>
          {askCardLines(ask).map((line) => (
            <p key={line} className="text-xs text-muted-foreground">
              {line}
            </p>
          ))}
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => decide("allowOnce")}>
          Allow once
        </Button>
        <Button size="sm" variant="outline" onClick={() => decide("allowAlways")} title={`Let agents ask ${ask.name} in this project without asking you`}>
          Always allow {ask.name}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => decide("deny")}>
          Deny
        </Button>
      </div>
    </div>
  );
}
