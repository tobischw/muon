import type { WidgetNode, WidgetSize } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { BadgeNode, CodeNode, DividerNode, ListNode, ProgressNode, StatNode, TableNode, TextNode } from "./Display";
import { ImageNode } from "./ImageNode";
import { ChoiceInput, SelectInput, SliderInput, TextInput, ToggleInput } from "./Inputs";
import { PreviewNode } from "./PreviewNode";
import { WidgetButton } from "./WidgetButton";

const GAP: Record<WidgetSize, string> = { sm: "gap-2", md: "gap-3", lg: "gap-5" };

/** In a row these keep their own size; everything else shares the width, wrapping when narrow. */
const INTRINSIC = new Set<WidgetNode["type"]>(["button", "badge", "divider", "image"]);

/** Children in a row or a column. Keyed by place and type, so an update keeps what stayed put. */
export function Nodes({ nodes, row = false, gap = null }: { nodes: readonly WidgetNode[]; row?: boolean; gap?: WidgetSize | null }) {
  return (
    <div className={cn("flex min-w-0", row ? "flex-row flex-wrap items-center" : "flex-col", GAP[gap ?? "md"])}>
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
      return (
        <section className="flex min-w-0 flex-col gap-2 rounded-lg border p-3">
          {node.title && <h4 className="text-sm font-medium">{node.title}</h4>}
          <Nodes nodes={node.children} />
        </section>
      );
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
