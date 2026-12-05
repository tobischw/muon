import { toast } from "sonner";
import { useExtensions } from "../store";
import { executeExtensionCommand } from "./backend";
import { statusKey, useExtensionHost } from "./store";

/** Text extensions show at the right of the title bar: one item per extension, only once set. */
export function StatusItems() {
  const items = useExtensions((s) => s.contributions?.statusItems);
  const texts = useExtensionHost((s) => s.statusTexts);
  const shown = new Set<string>();
  const visible = (items ?? []).filter((item) => {
    if (!texts[statusKey(item.extensionId, item.id)] || shown.has(item.extensionId)) return false;
    shown.add(item.extensionId);
    return true;
  });
  if (visible.length === 0) return null;
  return (
    <div className="flex shrink-0 items-center gap-1">
      {visible.map((item) => {
        const text = texts[statusKey(item.extensionId, item.id)];
        const run = item.command;
        return (
          <button
            key={statusKey(item.extensionId, item.id)}
            type="button"
            title={item.tooltip}
            disabled={!run}
            onClick={() =>
              run && executeExtensionCommand(item.extensionId, run).catch((err: unknown) => toast.error(`Couldn't run ${item.tooltip}`, { description: String(err) }))
            }
            className="h-7 rounded-md px-2 font-mono text-xs text-muted-foreground tabular-nums enabled:hover:bg-accent enabled:hover:text-foreground"
          >
            {text}
          </button>
        );
      })}
    </div>
  );
}
