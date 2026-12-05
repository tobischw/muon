import { ChevronDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { chosenProfile, ModelProfileMenu, useModelProfileOptions } from "@/features/providers";
import type { ControlProps } from "./types";

/** The model profile: each option shows what its tiers resolve to now, and which keys it still needs. */
export function ModelProfileControl({ id, describedBy, value, onChange }: ControlProps<string>) {
  const options = useModelProfileOptions();
  const chosen = chosenProfile(options, value);
  return (
    <ModelProfileMenu options={options} value={chosen.id} onChange={onChange}>
      <Button id={id} variant="outline" size="sm" aria-describedby={describedBy} className="max-w-72 min-w-40 justify-between font-normal">
        <span className="truncate">{chosen.title}</span>
        <ChevronDown className="text-muted-foreground" />
      </Button>
    </ModelProfileMenu>
  );
}
