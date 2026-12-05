import type { ReactNode } from "react";
import type { ProjectHookFileStatus, ProjectId } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { decideMcpServer, decideProjectHooks } from "./actions";
import { ApprovalButtons, ToneDot } from "./ApprovalButtons";
import { McpServerRow } from "./McpServerRow";
import { hookFileDecision, hookFileIsPending, hookTrigger, pendingFirst, serverIsPending } from "./tools-and-hooks";
import { useMcpServers, useProjectHooks } from "./use-project-tools";

/**
 * The MCP servers the project's threads get and the project's own hook files, with Approve and
 * Deny for the ones from the project's files. Hidden while there are none.
 */
export function ToolsAndHooks({ projectId }: { projectId: ProjectId }) {
  const servers = useMcpServers(projectId);
  const hooks = useProjectHooks(projectId);
  const extensions = useExtensions((s) => s.list?.extensions);

  const serverList = servers.status === "ready" ? pendingFirst(servers.data, serverIsPending) : [];
  const files = hooks.load.status === "ready" ? pendingFirst(hooks.load.data, hookFileIsPending) : [];
  if (serverList.length === 0 && files.length === 0) return null;

  const sourceOf = (extensionId: string | null) =>
    extensionId === null ? "Project" : (extensions?.find((e) => e.id === extensionId)?.displayName ?? extensionId);
  const decideHooks = async (file: string, approved: boolean) => {
    await decideProjectHooks(projectId, file, approved);
    hooks.refresh();
  };

  return (
    <section aria-label="MCP servers and hooks" className="flex max-h-[45%] shrink-0 flex-col gap-3 overflow-y-auto border-b px-4 py-3">
      {serverList.length > 0 && (
        <Group title="MCP servers">
          {serverList.map((server) => (
            <McpServerRow
              key={server.name}
              server={server}
              source={sourceOf(server.extensionId)}
              onDecide={(approved) => void decideMcpServer(projectId, server.name, approved)}
            />
          ))}
        </Group>
      )}
      {files.length > 0 && (
        <Group title="Hooks">
          {files.map((file) => (
            <HookFileRow key={file.file} file={file} onDecide={(approved) => void decideHooks(file.file, approved)} />
          ))}
        </Group>
      )}
    </section>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div>
      <h2 className="pb-1.5 text-xs text-muted-foreground">{title}</h2>
      <ul className="flex flex-col gap-2.5">{children}</ul>
    </div>
  );
}

const HOOK_FILE_LABEL: Record<ProjectHookFileStatus["state"], string> = {
  needsApproval: "Needs approval",
  approved: "Approved",
  denied: "Denied",
};

/** A hook file and exactly what each of its hooks runs. Approval covers the file as written now. */
function HookFileRow({ file, onDecide }: { file: ProjectHookFileStatus; onDecide: (approved: boolean) => void }) {
  const tone = file.state === "needsApproval" ? "attention" : file.state === "approved" ? "ok" : "off";
  return (
    <li className="flex flex-col gap-1 text-sm">
      <div className="flex min-h-6 items-center gap-2">
        <ToneDot tone={tone} />
        <code className="selectable min-w-0 truncate font-mono text-xs font-medium" title={file.file}>
          {file.file}
        </code>
        <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{HOOK_FILE_LABEL[file.state]}</span>
        <ApprovalButtons decision={hookFileDecision(file)} onDecide={onDecide} />
      </div>
      <ul className="flex flex-col gap-1 pl-4">
        {file.hooks.map((hook, index) => (
          <li key={index} className="flex flex-col text-xs">
            <span>{hookTrigger(hook)}</span>
            <code className="selectable font-mono break-all text-muted-foreground">{hook.command}</code>
          </li>
        ))}
      </ul>
    </li>
  );
}
