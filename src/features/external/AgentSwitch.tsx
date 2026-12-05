import { Switch } from "radix-ui";
import { setExternalAgentEnabled } from "./store";

/** Turns one external agent on or off (`externalAgents.disabled`). */
export function AgentSwitch({ id, name, enabled }: { id: string; name: string; enabled: boolean }) {
  return (
    <Switch.Root
      checked={enabled}
      onCheckedChange={(on) => void setExternalAgentEnabled(id, on)}
      aria-label={enabled ? `Turn off ${name}` : `Turn on ${name}`}
      title={enabled ? `${name} can be mentioned` : `${name} is off`}
      className="inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
    >
      <Switch.Thumb className="pointer-events-none block size-4 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[18px] data-[state=unchecked]:translate-x-0.5" />
    </Switch.Root>
  );
}
