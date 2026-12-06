import { useState } from "react";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { errorLine } from "./join-dialog";
import { useSharedProject } from "./use-people";

/**
 * Whether the members of this computer can find the project in Join and ask to join it, and the
 * line they see beside its name (protocol §12.6). They never see what's in it.
 */
export function ListedForTeam({ projectId }: { projectId: ProjectId }) {
  const policy = useSharedProject(projectId)?.policy;
  const [description, setDescription] = useState(policy?.description ?? "");
  const [error, setError] = useState<string | null>(null);
  if (!policy) return null;

  const save = (listed: boolean, line: string) => {
    setError(null);
    api.setProjectListed(projectId, listed, line.trim() || null).catch((err) => setError(errorLine(err)));
  };

  return (
    <>
      <span className="text-muted-foreground">Team</span>
      <div className="flex min-w-0 flex-col gap-2">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={policy.discoverable} onChange={(e) => save(e.target.checked, description)} className="size-3.5 accent-foreground" />
          Listed for the team
        </label>
        {policy.discoverable && (
          <Input
            placeholder="What it's for"
            value={description}
            maxLength={140}
            onChange={(e) => setDescription(e.target.value)}
            onBlur={() => description !== (policy.description ?? "") && save(true, description)}
            className="h-8"
          />
        )}
        {error && <span className="text-status-failed">{error}</span>}
      </div>
    </>
  );
}
