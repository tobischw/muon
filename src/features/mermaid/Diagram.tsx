import { fadeIn } from "@/lib/motion";
import { cn } from "@/lib/utils";
import { useMermaid, type MermaidRender } from "./use-mermaid";

/** Fits Mermaid's SVG (width 100%, max-width its natural size) into its box, centered. */
export const SVG_FIT = "[&_svg]:mx-auto [&_svg]:block [&_svg]:h-full [&_svg]:w-full";

interface DiagramBodyProps {
  render: MermaidRender;
  code: string;
  /** Classes for the box the SVG sits in, e.g. its height. */
  className?: string;
}

/** A render's result: the SVG fading in, a quiet line while it renders, or the error with the source. */
export function DiagramBody({ render, code, className }: DiagramBodyProps) {
  switch (render.status) {
    case "loading":
      return <p className={cn("px-3 py-2 text-xs text-muted-foreground", className)}>Rendering diagram…</p>;
    case "error":
      return <MermaidError error={render.error} code={code} />;
    case "ready":
      // Mermaid sanitizes the SVG itself (`securityLevel: "strict"`).
      return <div ref={fadeIn} className={cn(SVG_FIT, className)} dangerouslySetInnerHTML={{ __html: render.svg }} />;
  }
}

/** Mermaid source as a diagram, sized by `className`. */
export function MermaidPreview({ code, className }: { code: string; className?: string }) {
  return <DiagramBody render={useMermaid(code)} code={code} className={className} />;
}

/** Calm, never thrown: what Mermaid said, then the source it said it about. */
export function MermaidError({ error, code }: { error: string; code: string }) {
  return (
    <div className="flex flex-col gap-2 p-3 text-sm">
      <p className="text-muted-foreground">Couldn't render this diagram.</p>
      <p className="font-mono text-xs whitespace-pre-wrap text-muted-foreground">{error}</p>
      <MermaidSource code={code} />
    </div>
  );
}

/** The source in the code-block look, without the frame: its host draws that. */
export function MermaidSource({ code, className }: { code: string; className?: string }) {
  return (
    <pre className={cn("m-0 overflow-x-auto rounded-md border-0 bg-muted/50 p-3 font-mono text-[13px] leading-relaxed", className)}>
      {code}
    </pre>
  );
}
