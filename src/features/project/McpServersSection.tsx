import { useState } from "react";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useExtensions } from "@/features/extensions/store";
import { AddMcpServerDialog } from "@/features/mcp-add/AddMcpServerDialog";
import { ClaudeCodeImport } from "@/features/mcp-add/ClaudeCodeImport";
import { useWorkspace } from "@/store/workspace";
import { decideMcpServer } from "./actions";
import { McpServerRow } from "./McpServerRow";
import { pendingFirst, serverIsPending } from "./tools-and-hooks";
import { useMcpServers } from "./use-project-tools";

/** Settings → MCP servers: the servers of the project in front, from its extensions and its own files. */
export function McpServersSection() {
  const projectId = useExtensions((s) => s.projectId);
  const extensions = useExtensions((s) => s.list?.extensions);
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const load = useMcpServers(projectId);
  const [adding, setAdding] = useState(false);

  if (!project) return <p className="py-2 pl-5 text-sm text-muted-foreground">Open a project to see its MCP servers.</p>;
  const servers = load.status === "ready" ? pendingFirst(load.data, serverIsPending) : [];
  const sourceOf = (extensionId: string | null) =>
    extensionId === null ? "Project" : (extensions?.find((e) => e.id === extensionId)?.displayName ?? extensionId);

  return (
    <div className="flex flex-col gap-3 py-2 pl-5">
      <p className="text-sm text-muted-foreground">
        In {project.name}. Extensions add servers; a project adds its own in <span className="font-mono">.mcp.json</span>, which
        run once you approve them.
      </p>
      <div className="flex gap-1">
        <Button size="sm" variant="outline" onClick={() => setAdding(true)}>
          <Plus />
          Add server
        </Button>
        <ClaudeCodeImport projectId={project.id} />
      </div>
      {adding && <AddMcpServerDialog projectId={project.id} onClose={() => setAdding(false)} />}
      {load.status === "error" && <p className="text-sm text-muted-foreground">{load.error}</p>}
      {load.status === "ready" && servers.length === 0 && <p className="text-sm text-muted-foreground">None yet.</p>}
      <ul className="flex flex-col gap-3">
        {servers.map((server) => (
          <McpServerRow
            key={server.name}
            server={server}
            source={sourceOf(server.extensionId)}
            onDecide={(approved) => void decideMcpServer(project.id, server.name, approved)}
          />
        ))}
      </ul>
    </div>
  );
}
