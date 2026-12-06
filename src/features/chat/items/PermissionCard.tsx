import { ShieldCheck, ShieldQuestion, ShieldX } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { ExternalAskCard } from "@/features/external/ExternalAskCard";
import { useApprovalControls } from "@/features/multiplayer/use-people";
import { api } from "@/lib/api";
import type { AgentId, AgentOptions, PermissionDecision, PermissionRequest, ProjectId } from "@/lib/protocol";

const DECIDED: Record<PermissionDecision, string> = {
  allowOnce: "Allowed",
  allowAlways: "Always allowed",
  deny: "Denied",
};

interface PermissionCardProps {
  agentId: AgentId;
  /** In a shared project, only approvers answer. */
  projectId: ProjectId;
  options: AgentOptions;
  request: PermissionRequest;
  decision: PermissionDecision | null;
  /** False once the request is no longer pending (e.g. the agent was stopped). */
  pending: boolean;
}

export function PermissionCard({ agentId, projectId, options, request, decision, pending }: PermissionCardProps) {
  const controls = useApprovalControls(projectId);
  // Asking an external agent is its own trust decision (docs/external-agents.md §9).
  if (request.externalAsk) {
    return <ExternalAskCard request={request} ask={request.externalAsk} decision={decision} pending={pending} />;
  }
  if (!pending) {
    const Icon = decision === "deny" ? ShieldX : ShieldCheck;
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
        <Icon className="size-4 shrink-0" />
        <span className="truncate">
          {decision ? DECIDED[decision] : "Not answered"} · {request.title}
        </span>
      </div>
    );
  }

  const decide = (d: PermissionDecision) =>
    api.resolvePermission(request.id, d).catch((err) => toast.error("Couldn't send your answer", { description: String(err) }));

  // Stop asking for the rest of this thread, and let this request through.
  const autoAllow = async () => {
    try {
      await api.configureAgent(agentId, { ...options, mode: "fullAuto" });
      await api.resolvePermission(request.id, "allowOnce");
    } catch (err) {
      toast.error("Couldn't switch to Auto-allow", { description: String(err) });
    }
  };

  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-start gap-2.5">
        <ShieldQuestion className="mt-0.5 size-4 shrink-0 text-status-waiting" />
        <div className="min-w-0">
          <div className="font-medium">{request.title}</div>
          {request.detail && (
            <pre className="selectable mt-1 overflow-x-auto font-mono text-[13px] whitespace-pre-wrap text-muted-foreground">
              {request.detail}
            </pre>
          )}
        </div>
      </div>
      {!controls.answer ? (
        <p className="text-sm text-muted-foreground">Waiting for an approver.</p>
      ) : (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => decide("allowOnce")}>
            Allow once
          </Button>
          {request.suggestedRule && controls.always && (
            <Button size="sm" variant="outline" onClick={() => decide("allowAlways")}>
              Always allow <code className="font-mono text-xs">{request.suggestedRule}</code>
            </Button>
          )}
          {controls.autoAllow && (
            <Button size="sm" variant="outline" onClick={() => void autoAllow()} title="Allow everything in this thread from now on">
              Auto-allow
            </Button>
          )}
          <Button size="sm" variant="ghost" onClick={() => decide("deny")}>
            Deny
          </Button>
        </div>
      )}
      {request.suggestedRule && request.ruleRunsProjectCode && (
        <p className="text-xs text-muted-foreground">This runs the project's own code, which the agent can edit.</p>
      )}
    </div>
  );
}
