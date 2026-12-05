import { ChevronDown } from "lucide-react";
import { useEffect, useId } from "react";
import { BooleanControl } from "@/features/preferences/controls/BooleanControl";
import { usePreferences, useSetting } from "@/features/preferences/store";
import { SMART_MODELS_SETTING } from "./model";
import { ModelProfileMenu } from "./ModelProfileMenu";
import { chosenProfile, MODEL_PROFILE_SETTING, THREAD_PROFILE } from "./profiles";
import { useModelProfileOptions } from "./use-model-profiles";

/** The smart models setting, at the foot of the composer's model picker, with the model profile it uses. */
export function SmartModelsToggle() {
  const id = useId();
  const on = useSetting<boolean>(SMART_MODELS_SETTING, true);
  const set = usePreferences((s) => s.set);
  const load = usePreferences((s) => s.load);
  useEffect(() => void load(), [load]);
  return (
    <div className="flex flex-col gap-2 border-t px-3 py-2.5">
      <div className="flex items-center gap-3">
        <label htmlFor={id} className="flex min-w-0 flex-1 flex-col">
          <span className="text-sm">Smart</span>
          <span id={`${id}-hint`} className="text-xs text-muted-foreground">
            Simple subagent work uses a smaller model, never above this one
          </span>
        </label>
        <BooleanControl id={id} labelId={id} describedBy={`${id}-hint`} value={on} onChange={(value) => void set(SMART_MODELS_SETTING, value)} />
      </div>
      {on && <ProfileRow />}
    </div>
  );
}

function ProfileRow() {
  const options = useModelProfileOptions();
  const value = useSetting<string>(MODEL_PROFILE_SETTING, THREAD_PROFILE);
  const set = usePreferences((s) => s.set);
  const chosen = chosenProfile(options, value);
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-xs text-muted-foreground">Models from</span>
      <ModelProfileMenu options={options} value={chosen.id} onChange={(next) => void set(MODEL_PROFILE_SETTING, next)}>
        <button type="button" className="flex min-w-0 items-center gap-1 truncate rounded-md text-xs outline-none hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50">
          <span className="truncate">{chosen.title}</span>
          <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
        </button>
      </ModelProfileMenu>
    </div>
  );
}
