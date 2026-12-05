// The read-only nodes: text, numbers, labels and blocks an agent shows.
import type { WidgetNode, WidgetSize, WidgetTone } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { Markdown } from "@/features/chat/items/Markdown";
import { LinkedText } from "@/features/chat/items/media/LinkedText";
import { CopyButton } from "@/features/preferences/CopyButton";
import { changeDirection, progressPercent, type ChangeDirection } from "./format";

type NodeOf<T extends WidgetNode["type"]> = Extract<WidgetNode, { type: T }>;

const TEXT_SIZE: Record<WidgetSize, string> = {
  sm: "[&_.markdown]:text-sm",
  md: "",
  lg: "[&_.markdown]:text-lg [&_.markdown]:font-medium [&_.markdown]:tracking-tight",
};

const TONE_TEXT: Record<WidgetTone, string> = {
  default: "",
  muted: "text-muted-foreground",
  success: "text-status-done",
  warning: "text-status-waiting",
  danger: "text-status-failed",
};

export function TextNode({ text, size, tone }: NodeOf<"text">) {
  return (
    <div className={cn("min-w-0", TEXT_SIZE[size ?? "md"], TONE_TEXT[tone ?? "default"])}>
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
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <span className="truncate text-xs text-muted-foreground">{label}</span>
      <span className="selectable flex items-baseline gap-2">
        <span className="text-2xl font-semibold tracking-tight tabular-nums">{value}</span>
        {change && <span className={cn("text-xs tabular-nums", CHANGE_TONE[changeDirection(change)])}>{change}</span>}
      </span>
    </div>
  );
}

const BADGE_TONE: Record<WidgetTone, string> = {
  default: "border-border text-foreground",
  muted: "border-transparent bg-muted text-muted-foreground",
  success: "border-status-done/40 bg-status-done/10 text-status-done",
  warning: "border-status-waiting/40 bg-status-waiting/10 text-status-waiting",
  danger: "border-status-failed/40 bg-status-failed/10 text-status-failed",
};

export function BadgeNode({ text, tone }: NodeOf<"badge">) {
  return (
    <span className={cn("inline-flex h-5 w-fit items-center rounded-full border px-2 text-xs font-medium whitespace-nowrap", BADGE_TONE[tone ?? "default"])}>
      {text}
    </span>
  );
}

export function ListNode({ items, ordered }: NodeOf<"list">) {
  const List = ordered ? "ol" : "ul";
  return (
    <List className={cn("selectable flex min-w-0 flex-col gap-1 pl-5", ordered ? "list-decimal" : "list-disc")}>
      {items.map((text, i) => (
        <li key={i}>
          <LinkedText text={text} />
        </li>
      ))}
    </List>
  );
}

/** Looks like a markdown table in the transcript. */
export function TableNode({ columns, rows }: NodeOf<"table">) {
  return (
    <div className="markdown selectable min-w-0">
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
  return (
    <div className="relative min-w-0">
      <pre
        data-language={language ?? undefined}
        className="selectable overflow-x-auto rounded-lg border bg-muted/50 p-3 pr-10 font-mono text-[13px] leading-relaxed"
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
  const percent = progressPercent(value);
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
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
