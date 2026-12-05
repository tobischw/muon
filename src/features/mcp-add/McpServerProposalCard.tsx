import { Plug } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { McpServerProposal, ProjectId } from "@/lib/protocol";
import type { McpServerProposalState } from "@/store/agents";
import { resolveServerProposal } from "./actions";
import { AddMcpServerDialog } from "./AddMcpServerDialog";
import { formFromEntry, SCOPE_OPTIONS } from "./form";
import { SecretInputs } from "./McpServerFields";
import { entrySecrets, isObject } from "./server";
import { ServerSummary } from "./ServerSummary";

interface McpServerProposalCardProps {
  projectId: ProjectId;
  proposal: McpServerProposal;
  state: McpServerProposalState;
  addedAs: string | null;
}

/** An agent's `add_mcp_server` call: what would run or connect, and where, to add, edit or cancel. */
export function McpServerProposalCard({ projectId, proposal, state, addedAs }: McpServerProposalCardProps) {
  const [secrets, setSecrets] = useState<Record<string, string>>({});
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);

  if (state !== "pending") {
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
        <Plug className="size-4 shrink-0" />
        <span className="truncate">{state === "added" ? `Added MCP server · ${addedAs ?? proposal.name}` : `Not added · ${proposal.name}`}</span>
      </div>
    );
  }

  const entry = isObject(proposal.server) ? proposal.server : {};
  const needed = entrySecrets(entry);
  const filled = needed.every((name) => secrets[name]);
  const scope = SCOPE_OPTIONS.find((s) => s.value === proposal.scope)?.label;
  const answer = async (add: Parameters<typeof resolveServerProposal>[1]) => {
    setBusy(true);
    await resolveServerProposal(proposal.id, add).catch(() => {});
    setBusy(false);
  };

  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-start gap-2.5">
        <Plug className="mt-0.5 size-4 shrink-0 text-status-waiting" />
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <div>
            <span className="font-medium">Add MCP server: {proposal.name}</span>
            <span className="text-muted-foreground"> · {scope}</span>
          </div>
          {proposal.reason && <p className="text-sm whitespace-pre-wrap text-muted-foreground">{proposal.reason}</p>}
          <ServerSummary entry={entry} details={proposal.details} />
          <SecretInputs names={needed} values={secrets} onChange={setSecrets} />
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={!filled || busy}
          onClick={() => void answer({ name: proposal.name, server: proposal.server, scope: proposal.scope, secrets })}
        >
          Add
        </Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => setEditing(true)}>
          Edit
        </Button>
        <Button size="sm" variant="ghost" disabled={busy} onClick={() => void answer(null)}>
          Cancel
        </Button>
      </div>
      {editing && (
        <AddMcpServerDialog
          projectId={projectId}
          initial={formFromEntry(proposal.name, entry, proposal.scope, false, secrets)}
          heading="Edit MCP server"
          onSubmit={(add) => resolveServerProposal(proposal.id, add)}
          onClose={() => setEditing(false)}
        />
      )}
    </div>
  );
}
