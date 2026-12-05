import { useEffect, useState } from "react";
import { toast } from "sonner";
import { PILLARS } from "@/features/brand";
import { usableModelId } from "@/features/providers";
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
  const models = useWorkspace((s) => s.models);
  const [saving, setSaving] = useState(false);

  // The draft was taken before the key step, when no model could be used; take one once they load.
  const model = usableModelId(models, draft.model);
  useEffect(() => {
    if (model !== draft.model) onChange({ ...draft, model });
  }, [model, draft, onChange]);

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
      art={PILLARS.limits.scene}
      title={PILLARS.limits.title}
      hint={PILLARS.limits.brief}
      primary={{ label: "Continue", onClick: () => void save(), disabled: saving }}
      onBack={onBack}
    >
      <ModePicker value={draft.mode} onChange={(mode) => onChange({ ...draft, mode })} />
      <ModelEffortPicker options={draft} onChange={onChange} />
    </StepLayout>
  );
}
