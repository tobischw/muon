import { Lock } from "lucide-react";
import { Highlighted } from "@/components/search/Highlighted";
import { Button } from "@/components/ui/button";
import type { JsonValue, SettingSpec } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { SettingControl } from "./controls/SettingControl";
import { isWide } from "./model";
import { isModified } from "./model";

interface SettingRowProps {
  spec: SettingSpec;
  value: JsonValue | undefined;
  /** `null` resets to the default. */
  onChange: (value: JsonValue | null) => void;
  onEditJson: () => void;
  /** While searching, to mark where the title matches. */
  query?: string;
  /** Set by the organization's managed.json, so it can't be changed here. */
  locked?: boolean;
}

/**
 * One setting: title, dotted key, description and its control. Modified ones get an accent bar and
 * a Reset; locked ones a lock, "Set by your organization" and a disabled control.
 */
export function SettingRow({
  spec,
  value,
  onChange,
  onEditJson,
  query = "",
  locked = false,
}: SettingRowProps) {
  const id = `setting-${spec.key}`;
  const labelId = `${id}-label`;
  const descriptionId = `${id}-description`;
  const modified = !locked && isModified(spec, value);
  const wide = isWide(spec);

  // The container query has to sit on a wrapper: an element's own `@lg:` classes never see its
  // own size, so on one element the row always stacked.
  return (
    <div className="group @container relative py-4 pr-2 pl-5">
      {modified && (
        <span
          aria-hidden
          className="absolute inset-y-4 left-0 w-0.5 rounded-full bg-foreground/60"
        />
      )}
      <div
        className={cn(
          "flex flex-col gap-x-8 gap-y-3",
          !wide && "@lg:flex-row @lg:items-start @lg:justify-between",
        )}
      >
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <div className="flex items-center gap-2">
            <label id={labelId} htmlFor={id} className="font-medium">
              <Highlighted text={spec.title} query={query} />
              {modified && <span className="sr-only"> (modified)</span>}
            </label>
            {locked && <Lock aria-hidden className="size-3.5 text-muted-foreground" />}
            {modified && (
              <Button
                variant="ghost"
                size="xs"
                onClick={() => onChange(null)}
                title={`Default: ${JSON.stringify(spec.default)}`}
                aria-label={`Reset ${spec.title} to default`}
                className="h-5 text-muted-foreground opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
              >
                Reset
              </Button>
            )}
          </div>
          <code className="selectable font-mono text-[11px] text-muted-foreground/80">
            {spec.key}
          </code>
          {spec.description && (
            <p
              id={descriptionId}
              className="mt-1 max-w-prose text-sm text-muted-foreground"
            >
              {spec.description}
            </p>
          )}
          {locked && <p className="mt-1 text-sm text-muted-foreground">Set by your organization</p>}
        </div>
        <div className={cn("min-w-0 @lg:shrink-0", wide && "w-full max-w-xl")}>
          {/* A disabled fieldset disables every control inside, whatever its kind. */}
          <fieldset disabled={locked} className="contents">
            <SettingControl
              spec={spec}
              value={value}
              onChange={onChange}
              onEditJson={onEditJson}
              id={id}
              labelId={labelId}
              describedBy={spec.description ? descriptionId : undefined}
            />
          </fieldset>
        </div>
      </div>
    </div>
  );
}
