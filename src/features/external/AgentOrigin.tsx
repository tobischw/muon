import { Ellipsis } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { setEnabled } from "@/features/extensions/actions";
import { useExtensions } from "@/features/extensions/store";
import { showExtension } from "@/features/extensions/view";
import { revealInFinder } from "@/lib/os";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { agentOrigin } from "./agent-row";

const LINK = "shrink-0 underline-offset-2 hover:text-foreground hover:underline";

/**
 * Where an agent is declared: "From <extension>" with a way to its page (and to disable all of it),
 * or the `~/.muon/agents` file with "Reveal file".
 */
export function AgentOrigin({ agent }: { agent: ExternalAgentSummary }) {
  const extensions = useExtensions((s) => s.list?.extensions);
  const origin = agentOrigin(agent, extensions ?? []);
  if (origin.kind === "file") {
    return (
      <p className="flex min-w-0 items-baseline gap-2 text-xs text-muted-foreground">
        <code className="selectable min-w-0 truncate font-mono" title={origin.path ?? undefined}>
          {origin.path ?? "~/.muon/agents"}
        </code>
        {origin.path && (
          <button type="button" onClick={() => revealInFinder(origin.path!)} className={LINK}>
            Reveal file
          </button>
        )}
      </p>
    );
  }
  const extension = extensions?.find((e) => e.id === origin.extensionId);
  return (
    <div className="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
      <span className="min-w-0 truncate">From {origin.name}</span>
      <button type="button" onClick={() => showExtension(origin.extensionId)} className={LINK}>
        Open in Extensions
      </button>
      {extension?.enabledGlobally && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-xs" aria-label={`More for ${origin.name}`} className="text-muted-foreground">
              <Ellipsis />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-64">
            <DropdownMenuItem onSelect={() => showExtension(origin.extensionId)}>Open in Extensions</DropdownMenuItem>
            {/* The switch turns off one agent; this turns off everything the extension adds. */}
            <DropdownMenuItem onSelect={() => void setEnabled(extension, false, false)} className="flex-col items-start gap-0">
              <span>Disable {origin.name}</span>
              <span className="text-xs text-muted-foreground">Turns off everything it adds, not only {agent.name}</span>
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </div>
  );
}
