import { DiagramBody } from "./Diagram";
import { PanZoom } from "./PanZoom";
import { useMermaid } from "./use-mermaid";

/** Mermaid source as a diagram filling its container, with pan and zoom. */
export function MermaidCanvas({ code }: { code: string }) {
  const render = useMermaid(code);
  if (render.status === "ready") return <PanZoom svg={render.svg} className="h-full" />;
  return (
    <div className="h-full overflow-y-auto">
      <DiagramBody render={render} code={code} />
    </div>
  );
}
