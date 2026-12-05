import { ListEnd, StepForward } from "lucide-react";
import { DropdownMenuSeparator } from "@/components/ui/dropdown-menu";
import type { MessageMode } from "@/lib/protocol";
import { Choice, Picker } from "./ComposerPicker";
import { MODE_HINT, MODE_LABEL, SEND_MODES, STOP_AND_SEND_SHORTCUT, shortcutFor } from "./send-mode";

interface SteerControlsProps {
  mode: MessageMode;
  onModeChange: (mode: MessageMode) => void;
  onStopAndSend: () => void;
  canSend: boolean;
}

/** Next to send while the agent works: when it reads the message, or stop it and send. */
export function SteerControls({ mode, onModeChange, onStopAndSend, canSend }: SteerControlsProps) {
  return (
    <Picker label={MODE_LABEL[mode]} heading="Send" icon={mode === "steer" ? StepForward : ListEnd} compactBelow="sm" align="end">
      {SEND_MODES.map((m) => (
        <Choice key={m} selected={m === mode} onSelect={() => onModeChange(m)} hint={MODE_HINT[m]} shortcut={shortcutFor(m, mode)}>
          {MODE_LABEL[m]}
        </Choice>
      ))}
      <DropdownMenuSeparator />
      <Choice selected={false} onSelect={onStopAndSend} disabled={!canSend} hint="Stops the agent first" shortcut={STOP_AND_SEND_SHORTCUT}>
        Stop and send
      </Choice>
    </Picker>
  );
}
