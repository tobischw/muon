import { Webhook } from "lucide-react";
import { hookAction, type HookRun } from "@/features/extensions/hook-line";
import { useExtensions } from "@/features/extensions/store";

interface HookRowProps {
  run: HookRun & { extensionId: string | null; reason: string | null };
}

/** A quiet line saying an extension's hook changed something, so it never happens unseen. */
export function HookRow({ run }: HookRowProps) {
  const name = useExtensions((s) =>
    run.extensionId ? (s.list?.extensions.find((e) => e.id === run.extensionId)?.displayName ?? run.extensionId) : "A project hook",
  );
  return (
    <div className="flex items-start gap-2.5 text-sm text-muted-foreground">
      <Webhook aria-hidden className="mt-0.5 size-4 shrink-0" />
      <p className="min-w-0">
        <span className="text-foreground/80">{name}</span> {hookAction(run)}
        {run.reason && <span className="selectable"> · {run.reason}</span>}
      </p>
    </div>
  );
}
