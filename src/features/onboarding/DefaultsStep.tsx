import { useState } from "react";
import { toast } from "sonner";
import { gaugeScene } from "@/features/brand";
import type { AgentOptions } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { ModelEffortPicker } from "./ModelEffortPicker";
import { ModePicker } from "./ModePicker";
import { StepLayout } from "./StepLayout";

interface DefaultsStepProps {
  draft: AgentOptions;
  onChange: (draft: AgentOptions) => void;
  onNext: () => void;
  onBack?: () => void;
}

/** Step 2: the user confirms how agents work. Saving the defaults completes onboarding. */
export function DefaultsStep({ draft, onChange, onNext, onBack }: DefaultsStepProps) {
  const setDefaults = useWorkspace((s) => s.setDefaults);
  const [saving, setSaving] = useState(false);

  const save = async () => {
    setSaving(true);
    try {
      await setDefaults(draft);
      onNext();
    } catch (err) {
      toast.error("Couldn't save defaults", { description: String(err) });
    } finally {
      setSaving(false);
    }
  };

  return (
    <StepLayout
      art={gaugeScene}
      title="How should agents work?"
      hint="You can change this later in Settings."
      primary={{ label: "Continue", onClick: () => void save(), disabled: saving }}
      onBack={onBack}
    >
      <ModePicker value={draft.mode} onChange={(mode) => onChange({ ...draft, mode })} />
      <ModelEffortPicker options={draft} onChange={onChange} />
    </StepLayout>
  );
}
