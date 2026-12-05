import type { AgentInfo } from "@/lib/protocol";
import { useRoutedModel } from "./use-routed-model";

/** The model an agent ran on, quietly, when smart models gave it a different one than its thread's. */
export function RoutedModel({ info }: { info: AgentInfo }) {
  const routed = useRoutedModel(info);
  if (!routed) return null;
  return (
    <span className="shrink-0 truncate text-xs text-muted-foreground" title={routed.tooltip}>
      {routed.label}
    </span>
  );
}
