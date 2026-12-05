import { Gauge, Shield } from "lucide-react";
import { ExtensionComposerActions } from "@/features/extensions/contributions/ComposerActions";
import { ModelName, ModelPicker, SmartModelsToggle } from "@/features/providers";
import type { AgentOptions, ContextUsage, Effort, PermissionMode } from "@/lib/protocol";
import { Choice, Picker, PickerTrigger } from "./ComposerPicker";
import { ContextMeter } from "./ContextMeter";

const EFFORTS: Effort[] = ["low", "medium", "high", "xhigh", "max"];
const EFFORT_LABEL: Record<Effort, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };

const MODES: PermissionMode[] = ["ask", "autoEdit", "fullAuto"];
const MODE_LABEL: Record<PermissionMode, string> = { ask: "Ask", autoEdit: "Auto-edit", fullAuto: "Auto-allow" };
const MODE_HINT: Record<PermissionMode, string> = {
  ask: "Asks before edits and commands",
  autoEdit: "Edits freely, asks before risky commands",
  fullAuto: "Never asks",
};

interface OptionsBarProps {
  options: AgentOptions;
  onChange: (options: AgentOptions) => void;
  /** How full the agent's context is; the meter is hidden while null. */
  context?: ContextUsage | null;
}

/**
 * Model (with how full its context is), effort and permission mode for one agent, then any
 * composer buttons extensions add.
 * Sits in the composer's `@container` toolbar: on a narrow one the provider name hides and
 * effort and permissions become icons.
 */
export function OptionsBar({ options, onChange, context = null }: OptionsBarProps) {
  return (
    <div className="flex min-w-0 items-center gap-0.5">
      <ModelPicker value={options.model} onChange={(model) => onChange({ ...options, model })} footer={<SmartModelsToggle />}>
        <PickerTrigger className="min-w-16 shrink">
          <span className="flex min-w-0 font-medium text-foreground">
            <ModelName id={options.model} providerClassName="hidden @xl:inline" />
          </span>
        </PickerTrigger>
      </ModelPicker>
      <ContextMeter context={context} />
      <Picker label={EFFORT_LABEL[options.effort]} heading="Effort" icon={Gauge}>
        {EFFORTS.map((e) => (
          <Choice key={e} selected={e === options.effort} onSelect={() => onChange({ ...options, effort: e })}>
            {EFFORT_LABEL[e]}
          </Choice>
        ))}
      </Picker>
      <Picker label={MODE_LABEL[options.mode]} heading="Permissions" icon={Shield}>
        {MODES.map((m) => (
          <Choice key={m} selected={m === options.mode} onSelect={() => onChange({ ...options, mode: m })} hint={MODE_HINT[m]}>
            {MODE_LABEL[m]}
          </Choice>
        ))}
      </Picker>
      <ExtensionComposerActions />
    </div>
  );
}
