import { useState } from "react";
import { Maximize2, Workflow } from "lucide-react";
import { Button } from "@/components/ui/button";
import { CopyButton } from "@/features/preferences/CopyButton";
import { Segmented } from "@/features/preview/Segmented";
import { DiagramBody, MermaidSource } from "./Diagram";
import { DiagramDialog } from "./DiagramDialog";
import { useMermaid } from "./use-mermaid";

type Mode = "preview" | "source";
const MODE_LABELS: Record<Mode, string> = { preview: "Preview", source: "Source" };

/** A Mermaid block in the chat: the rendered diagram or its source, copyable, and expandable to pan and zoom. */
export function MermaidDiagram({ code }: { code: string }) {
  const render = useMermaid(code);
  const [mode, setMode] = useState<Mode>("preview");
  const [expanded, setExpanded] = useState(false);

  return (
    <div className="overflow-hidden rounded-lg border">
      <div className="flex h-8 items-center gap-1.5 border-b pr-1 pl-3 text-xs text-muted-foreground">
        <Workflow className="size-3.5 shrink-0" />
        <span>Diagram</span>
        <span className="flex-1" />
        <Segmented options={MODE_LABELS} value={mode} onChange={setMode} />
        <CopyButton text={code} label="Copy source" />
        <Button
          size="icon-xs"
          variant="ghost"
          aria-label="Expand diagram"
          title="Expand"
          disabled={render.status !== "ready"}
          onClick={() => setExpanded(true)}
          className="text-muted-foreground"
        >
          <Maximize2 />
        </Button>
      </div>
      {mode === "source" ? (
        <MermaidSource code={code} className="rounded-none bg-muted/30" />
      ) : (
        <DiagramBody render={render} code={code} className="p-4 [&_svg]:h-auto [&_svg]:max-h-[28rem]" />
      )}
      {expanded && render.status === "ready" && <DiagramDialog svg={render.svg} onClose={() => setExpanded(false)} />}
    </div>
  );
}
