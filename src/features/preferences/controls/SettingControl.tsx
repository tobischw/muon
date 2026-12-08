import type { JsonValue, SettingSpec } from "@/lib/protocol";
import { EDITOR_THEME_SETTING } from "@/features/extensions/contributions/editor-themes";
import { COLOR_THEME_SETTING } from "@/features/extensions/contributions/themes";
import { MODEL_PROFILE_SETTING, OWN_PROFILES_SETTING } from "@/features/providers";
import { previewTheme } from "@/features/themes/preview";
import { asStringList, readAs } from "../model";
import { BooleanControl } from "./BooleanControl";
import { EnumControl } from "./EnumControl";
import { JsonSummary } from "./JsonSummary";
import { ModelControl } from "./ModelControl";
import { ModelProfileControl } from "./ModelProfileControl";
import { NumberControl } from "./NumberControl";
import { OwnProfilesControl } from "./OwnProfilesControl";
import { StringControl } from "./StringControl";
import { StringListControl } from "./StringListControl";

interface SettingControlProps {
  spec: SettingSpec;
  value: JsonValue | undefined;
  onChange: (value: JsonValue) => void;
  /** Switches the page to settings.json, where structured values are edited. */
  onEditJson: () => void;
  id: string;
  labelId: string;
  describedBy?: string;
}

/** Model ids come from installed providers, so this one gets a model picker whatever its kind. */
const MODEL_SETTING = "agent.defaultModel";

/** Theme settings show the option under the pointer before it's chosen. */
const THEME_PREVIEWS: Record<string, (value: string | null) => void> = {
  [COLOR_THEME_SETTING]: (value) => previewTheme(value === null ? null : { colorTheme: value }),
  [EDITOR_THEME_SETTING]: (value) => previewTheme(value === null ? null : { editorTheme: value }),
};

/** The control for a setting's kind. */
export function SettingControl({ spec, value, onEditJson, ...rest }: SettingControlProps) {
  const { kind } = spec;
  if (spec.key === MODEL_SETTING) return <ModelControl {...rest} value={readAs<string>(value, "")} />;
  // Profiles show what their tiers resolve to now, which only the engine knows.
  if (spec.key === MODEL_PROFILE_SETTING) return <ModelProfileControl {...rest} value={readAs<string>(value, "")} />;
  if (spec.key === OWN_PROFILES_SETTING) return <OwnProfilesControl onEditJson={onEditJson} />;
  switch (kind.type) {
    case "boolean":
      return <BooleanControl {...rest} value={readAs<boolean>(value, false)} />;
    case "integer":
    case "number":
      return <NumberControl {...rest} kind={kind} value={readAs<number>(value, 0)} />;
    case "string":
      return <StringControl {...rest} multiline={kind.multiline} value={readAs<string>(value, "")} />;
    case "enum":
      return <EnumControl {...rest} options={kind.options} value={readAs<string>(value, "")} onPreview={THEME_PREVIEWS[spec.key]} />;
    case "stringList":
      return <StringListControl {...rest} value={asStringList(value)} />;
    case "json":
      // Structured values have their own views (e.g. Extensions → Manage sources) or settings.json.
      return <JsonSummary value={value} onEdit={onEditJson} />;
  }
}
