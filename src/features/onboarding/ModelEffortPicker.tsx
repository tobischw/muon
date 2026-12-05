import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { ModelName, ModelPicker } from "@/features/providers";
import type { AgentOptions, Effort } from "@/lib/protocol";

const EFFORTS: Effort[] = ["low", "medium", "high", "xhigh", "max"];
const EFFORT_LABEL: Record<Effort, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };

interface ModelEffortPickerProps {
  options: AgentOptions;
  onChange: (options: AgentOptions) => void;
}

/** Compact model and effort pickers for the default agent options. */
export function ModelEffortPicker({ options, onChange }: ModelEffortPickerProps) {
  const pickEffort = (value: string) => {
    const effort = EFFORTS.find((e) => e === value);
    if (effort) onChange({ ...options, effort });
  };

  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
      <Labeled label="Model">
        {/* Settings aren't reachable during onboarding, so models without a key just can't be picked. */}
        <ModelPicker value={options.model} onChange={(model) => onChange({ ...options, model })} offerAddKey={false}>
          <Button variant="outline" size="sm" className="max-w-72">
            <ModelName id={options.model} />
            <ChevronDown className="size-3.5 text-muted-foreground" />
          </Button>
        </ModelPicker>
      </Labeled>
      <Picker label="Effort" value={EFFORT_LABEL[options.effort]}>
        <DropdownMenuRadioGroup value={options.effort} onValueChange={pickEffort}>
          {EFFORTS.map((e) => (
            <DropdownMenuRadioItem key={e} value={e}>
              {EFFORT_LABEL[e]}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </Picker>
    </div>
  );
}

function Labeled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2 text-sm">
      <span className="text-muted-foreground">{label}</span>
      {children}
    </div>
  );
}

function Picker({ label, value, children }: { label: string; value: string; children: ReactNode }) {
  return (
    <Labeled label={label}>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="outline" size="sm">
            {value}
            <ChevronDown className="size-3.5 text-muted-foreground" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="min-w-56">
          {children}
        </DropdownMenuContent>
      </DropdownMenu>
    </Labeled>
  );
}
