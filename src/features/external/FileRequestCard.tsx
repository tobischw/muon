import { ShieldCheck, ShieldQuestion, ShieldX } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { formatBytes } from "@/features/chat/attachments/rules";
import { api } from "@/lib/api";
import type { FileShareDecision, FileShareEntry, FileShareRequest } from "@/lib/protocol";
import { ALL_FILES } from "./allow-all";
import { AllowAllFilesDialog } from "./AllowAllFilesDialog";
import { decisionLine, requestTitle, splitSecrets } from "./files";

interface FileRequestCardProps {
  agentName: string;
  /** Where files go, for the "Allow all files" warning. */
  host?: string;
  request: FileShareRequest;
  decision: FileShareDecision | null;
  rule: string | null;
  /** False once answered, or once the reply ended (e.g. stopped, or Muon restarted). */
  pending: boolean;
}

/**
 * Asks before files go to an external agent: the exact files and sizes, then Allow once, Always
 * allow a glob for this agent, or Deny. Secrets are listed apart and need their own button.
 * Never affected by the thread's permission mode.
 */
export function FileRequestCard({ agentName, host, request, decision, rule, pending }: FileRequestCardProps) {
  const [glob, setGlob] = useState(request.suggestedGlob ?? "");
  const [confirmAll, setConfirmAll] = useState(false);
  if (!pending) {
    const Icon = decision === "deny" || decision === null ? ShieldX : ShieldCheck;
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-sm text-muted-foreground">
        <Icon className="size-4 shrink-0" />
        <span className="truncate">{decisionLine(request, decision, rule)}</span>
      </div>
    );
  }

  const decide = (d: FileShareDecision, always: string = glob) =>
    api
      .resolveExternalFiles(request.id, d, d === "allowAlways" ? always : null)
      .catch((err) => toast.error("Couldn't send your answer", { description: String(err) }));
  const { ordinary, secrets } = splitSecrets(request);

  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-start gap-2.5">
        <ShieldQuestion className="mt-0.5 size-4 shrink-0 text-status-waiting" />
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="font-medium">{requestTitle(agentName, request)}</div>
          {request.reason && <p className="text-sm text-muted-foreground">{request.reason}</p>}
          <FileList files={ordinary} />
          {secrets.length > 0 && (
            <>
              <p className="text-xs text-muted-foreground">These look like secrets and stay here unless you send them too:</p>
              <FileList files={secrets} />
            </>
          )}
          {request.skipped.length > 0 && (
            <ul className="selectable font-mono text-xs text-muted-foreground">
              {request.skipped.map((s) => (
                <li key={s.path}>
                  {s.path} · {s.reason}
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {ordinary.length > 0 && (
          <Button size="sm" onClick={() => void decide("allowOnce")}>
            Allow once
          </Button>
        )}
        {request.suggestedGlob !== null && (
          <span className="flex items-center gap-1">
            <Button size="sm" variant="outline" onClick={() => void decide("allowAlways")} disabled={!glob.trim()}>
              Always allow for {agentName}
            </Button>
            <input
              aria-label="Files to always allow"
              value={glob}
              onChange={(e) => setGlob(e.target.value)}
              spellCheck={false}
              className="h-8 w-36 rounded-md border bg-transparent px-2 font-mono text-xs"
            />
          </span>
        )}
        {request.suggestedGlob !== null && (
          <Button size="sm" variant="ghost" onClick={() => setConfirmAll(true)}>
            Allow all files…
          </Button>
        )}
        {secrets.length > 0 && (
          <Button size="sm" variant="outline" onClick={() => void decide("allowWithSecrets")}>
            Send secrets too
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={() => void decide("deny")}>
          Deny
        </Button>
      </div>
      <AllowAllFilesDialog
        open={confirmAll}
        agentName={agentName}
        host={host ?? null}
        projectName={null}
        onCancel={() => setConfirmAll(false)}
        onConfirm={() => {
          setConfirmAll(false);
          void decide("allowAlways", ALL_FILES);
        }}
      />
    </div>
  );
}

function FileList({ files }: { files: readonly FileShareEntry[] }) {
  return (
    <ul className="selectable flex flex-col font-mono text-[13px]">
      {files.map((f) => (
        <li key={f.path} className="flex gap-3">
          <span className="min-w-0 truncate">{f.path}</span>
          <span className="shrink-0 text-muted-foreground tabular-nums">{formatBytes(f.bytes)}</span>
        </li>
      ))}
    </ul>
  );
}
