// The read-only nodes: text, numbers, labels and blocks an agent shows.
import type { WidgetNode, WidgetSize, WidgetTone } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { Markdown } from "@/features/chat/items/Markdown";
import { LinkedText } from "@/features/chat/items/media/LinkedText";
import { CopyButton } from "@/components/CopyButton";
import { useWidget } from "./context";
import { changeDirection, progressPercent, type ChangeDirection } from "./format";

type NodeOf<T extends WidgetNode["type"]> = Extract<WidgetNode, { type: T }>;

const TEXT_SIZE: Record<WidgetSize, string> = {
  sm: "[&_.markdown]:text-sm",
  md: "",
  lg: "[&_.markdown]:text-lg [&_.markdown]:font-medium [&_.markdown]:tracking-tight",
};
const COMPACT_TEXT_SIZE: Record<WidgetSize, string> = {
  sm: "[&_.markdown]:text-xs",
  md: "[&_.markdown]:text-[13px]",
  lg: "[&_.markdown]:text-sm [&_.markdown]:font-medium",
};

const TONE_TEXT: Record<WidgetTone, string> = {
  default: "",
  muted: "text-muted-foreground",
  success: "text-status-done",
  warning: "text-status-waiting",
  danger: "text-status-failed",
};

export function TextNode({ text, size, tone }: NodeOf<"text">) {
  const { compact } = useWidget();
  return (
    <div className={cn("min-w-0", (compact ? COMPACT_TEXT_SIZE : TEXT_SIZE)[size ?? "md"], TONE_TEXT[tone ?? "default"])}>
      <Markdown text={text} />
    </div>
  );
}

const CHANGE_TONE: Record<ChangeDirection, string> = {
  up: "text-status-done",
  down: "text-status-failed",
  flat: "text-muted-foreground",
};

export function StatNode({ label, value, change }: NodeOf<"stat">) {
  const { compact } = useWidget();
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <span className="truncate text-xs text-muted-foreground">{label}</span>
      <span className="selectable flex items-baseline gap-2">
        <span className={cn("font-semibold tracking-tight tabular-nums", compact ? "text-lg" : "text-2xl")}>{value}</span>
        {change && <span className={cn("text-xs tabular-nums", CHANGE_TONE[changeDirection(change)])}>{change}</span>}
      </span>
    </div>
  );
}

const BADGE_TONE: Record<WidgetTone, string> = {
  default: "border-border text-foreground",
  muted: "border-transparent bg-muted text-muted-foreground",
  success: "border-border text-status-done",
  warning: "border-border text-status-waiting",
  danger: "border-border text-status-failed",
};

export function BadgeNode({ text, tone }: NodeOf<"badge">) {
  const { compact } = useWidget();
  return (
    <span
      className={cn(
        "inline-flex w-fit items-center rounded-full border font-medium whitespace-nowrap",
        compact ? "h-4 px-1.5 text-[11px]" : "h-5 px-2 text-xs",
        BADGE_TONE[tone ?? "default"],
      )}
    >
      {text}
    </span>
  );
}

export function ListNode({ items, ordered }: NodeOf<"list">) {
  const { compact } = useWidget();
  const List = ordered ? "ol" : "ul";
  return (
    <List
      className={cn(
        "selectable flex min-w-0 flex-col",
        compact ? "gap-0.5 pl-4 text-[13px]" : "gap-1 pl-5",
        ordered ? "list-decimal" : "list-disc",
      )}
    >
      {items.map((text, i) => (
        <li key={i}>
          <LinkedText text={text} />
        </li>
      ))}
    </List>
  );
}

/** Smaller type and cells than the markdown table's. */
const COMPACT_TABLE = "[&_table]:text-xs [&_td]:px-2 [&_td]:py-1 [&_th]:px-2 [&_th]:py-1";

/** Looks like a markdown table in the transcript. */
export function TableNode({ columns, rows }: NodeOf<"table">) {
  const { compact } = useWidget();
  return (
    <div className={cn("markdown selectable min-w-0", compact && COMPACT_TABLE)}>
      <div className="markdown-table">
        <table>
          <thead>
            <tr>
              {columns.map((column, i) => (
                <th key={i}>{column}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, r) => (
              <tr key={r}>
                {columns.map((_, c) => (
                  <td key={c}>
                    <LinkedText text={row[c] ?? ""} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function CodeNode({ text, language }: NodeOf<"code">) {
  const { compact } = useWidget();
  return (
    <div className="relative min-w-0">
      <pre
        data-language={language ?? undefined}
        className={cn(
          "selectable overflow-x-auto rounded-lg border bg-muted/50 pr-10 font-mono leading-relaxed",
          compact ? "p-2 text-xs" : "p-3 text-[13px]",
        )}
      >
        <code>{text}</code>
      </pre>
      <div className="absolute top-1.5 right-1.5">
        <CopyButton text={text} label="Copy code" />
      </div>
    </div>
  );
}

export function ProgressNode({ value, label }: NodeOf<"progress">) {
  const { compact } = useWidget();
  const percent = progressPercent(value);
  return (
    <div className={cn("flex min-w-0 flex-col", compact ? "gap-1" : "gap-1.5")}>
      <div className="flex items-baseline justify-between gap-3 text-xs text-muted-foreground">
        <span className="truncate">{label}</span>
        <span className="tabular-nums">{percent}%</span>
      </div>
      <div
        role="progressbar"
        aria-label={label ?? "Progress"}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        className="h-1 overflow-hidden rounded-full bg-muted"
      >
        <div className="h-full rounded-full bg-foreground transition-[width] duration-500 ease-(--motion-ease)" style={{ width: `${percent}%` }} />
      </div>
    </div>
  );
}

export function DividerNode({ vertical }: { vertical: boolean }) {
  return <div role="separator" aria-orientation={vertical ? "vertical" : "horizontal"} className={cn("shrink-0 bg-border", vertical ? "w-px self-stretch" : "h-px w-full")} />;
}
