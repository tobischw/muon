import { Switch } from "radix-ui";
import type { ControlProps } from "./types";

export function BooleanControl({ id, describedBy, value, onChange }: ControlProps<boolean>) {
  return (
    <Switch.Root
      id={id}
      checked={value}
      onCheckedChange={onChange}
      aria-describedby={describedBy}
      className="inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
    >
      <Switch.Thumb className="pointer-events-none block size-4 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[18px] data-[state=unchecked]:translate-x-0.5" />
    </Switch.Root>
  );
}
