import { useEffect, useId } from "react";
import { BooleanControl } from "@/features/preferences/controls/BooleanControl";
import { usePreferences, useSetting } from "@/features/preferences/store";
import { SMART_MODELS_SETTING } from "./model";

/** The smart models setting, at the foot of the composer's model picker. */
export function SmartModelsToggle() {
  const id = useId();
  const on = useSetting<boolean>(SMART_MODELS_SETTING, true);
  const set = usePreferences((s) => s.set);
  const load = usePreferences((s) => s.load);
  useEffect(() => void load(), [load]);
  return (
    <div className="flex items-center gap-3 border-t px-3 py-2.5">
      <label htmlFor={id} className="flex min-w-0 flex-1 flex-col">
        <span className="text-sm">Smart</span>
        <span id={`${id}-hint`} className="text-xs text-muted-foreground">
          Simple subagent work uses a smaller model, never above this one
        </span>
      </label>
      <BooleanControl id={id} labelId={id} describedBy={`${id}-hint`} value={on} onChange={(value) => void set(SMART_MODELS_SETTING, value)} />
    </div>
  );
}
