import type { WidgetNode, WidgetSize } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { BadgeNode, CodeNode, DividerNode, ListNode, ProgressNode, StatNode, TableNode, TextNode } from "./Display";
import { ImageNode } from "./ImageNode";
import { ChoiceInput, SelectInput, SliderInput, TextInput, ToggleInput } from "./Inputs";
import { useWidget } from "./context";
import { PreviewNode } from "./PreviewNode";
import { WidgetButton } from "./WidgetButton";

const GAP: Record<WidgetSize, string> = { sm: "gap-2", md: "gap-3", lg: "gap-5" };
const COMPACT_GAP: Record<WidgetSize, string> = { sm: "gap-1.5", md: "gap-2", lg: "gap-3" };

/** In a row these keep their own size; everything else shares the width, wrapping when narrow. */
const INTRINSIC = new Set<WidgetNode["type"]>(["button", "badge", "divider", "image"]);

/** Children in a row or a column. Keyed by place and type, so an update keeps what stayed put. */
export function Nodes({ nodes, row = false, gap = null }: { nodes: readonly WidgetNode[]; row?: boolean; gap?: WidgetSize | null }) {
  const { compact } = useWidget();
  return (
    <div className={cn("flex min-w-0", row ? "flex-row flex-wrap items-center" : "flex-col", (compact ? COMPACT_GAP : GAP)[gap ?? "md"])}>
      {nodes.map((node, i) =>
        row && !INTRINSIC.has(node.type) ? (
          <div key={`${i}:${node.type}`} className="min-w-0 flex-1 basis-40">
            <Node node={node} inRow />
          </div>
        ) : (
          <Node key={`${i}:${node.type}`} node={node} inRow={row} />
        ),
      )}
    </div>
  );
}

function Node({ node, inRow }: { node: WidgetNode; inRow: boolean }) {
  switch (node.type) {
    case "row":
      return <Nodes nodes={node.children} row gap={node.gap} />;
    case "column":
      return <Nodes nodes={node.children} gap={node.gap} />;
    case "card":
      return <CardNode title={node.title} nodes={node.children} />;
    case "divider":
      return <DividerNode vertical={inRow} />;
    case "text":
      return <TextNode {...node} />;
    case "stat":
      return <StatNode {...node} />;
    case "badge":
      return <BadgeNode {...node} />;
    case "list":
      return <ListNode {...node} />;
    case "table":
      return <TableNode {...node} />;
    case "code":
      return <CodeNode {...node} />;
    case "progress":
      return <ProgressNode {...node} />;
    case "image":
      return <ImageNode src={node.src} alt={node.alt} />;
    case "preview":
      return <PreviewNode target={node.target} height={node.height} />;
    case "choice":
      return <ChoiceInput node={node} />;
    case "toggle":
      return <ToggleInput node={node} />;
    case "slider":
      return <SliderInput node={node} />;
    case "select":
      return <SelectInput node={node} />;
    case "text_input":
      return <TextInput node={node} />;
    case "button":
      return <WidgetButton node={node} />;
  }
}

function CardNode({ title, nodes }: { title: string | null; nodes: readonly WidgetNode[] }) {
  const { compact } = useWidget();
  return (
    <section className={cn("flex min-w-0 flex-col rounded-lg border", compact ? "gap-1.5 p-2" : "gap-2 p-3")}>
      {title && <h4 className={cn("font-medium", compact ? "text-[13px]" : "text-sm")}>{title}</h4>}
      <Nodes nodes={nodes} />
    </section>
  );
}
