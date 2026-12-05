import { Check, ChevronDown } from "lucide-react";
import { DropdownMenu, RadioGroup } from "radix-ui";
import { Button } from "@/components/ui/button";
import type { SettingKind } from "@/lib/protocol";
import type { ControlProps } from "./types";

type EnumOption = Extract<SettingKind, { type: "enum" }>["options"][number];
type EnumProps = ControlProps<string> & {
  options: EnumOption[];
  /** Called with the option under the pointer or keyboard focus, and null when the menu closes. */
  onPreview?: (value: string | null) => void;
};

/** Up to this many options show as a segmented control; more open a menu. */
const MAX_SEGMENTS = 3;

export function EnumControl(props: EnumProps) {
  return props.options.length <= MAX_SEGMENTS ? <Segmented {...props} /> : <Menu {...props} />;
}

function Segmented({ labelId, describedBy, value, onChange, options }: EnumProps) {
  const selected = options.find((o) => o.value === value);
  return (
    // Beside the setting's text it lines up on the right; stacked under it, on the left.
    <div className="flex flex-col items-start gap-1.5 @lg:items-end">
      <RadioGroup.Root
        value={value}
        onValueChange={onChange}
        orientation="horizontal"
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        className="inline-flex rounded-lg border p-0.5"
      >
        {options.map((o) => (
          <RadioGroup.Item
            key={o.value}
            value={o.value}
            title={o.description || undefined}
            className="h-7 rounded-md px-3 text-sm text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-secondary data-[state=checked]:text-foreground"
          >
            {o.label}
          </RadioGroup.Item>
        ))}
      </RadioGroup.Root>
      {selected?.description && <p className="max-w-72 text-xs text-muted-foreground @lg:text-right">{selected.description}</p>}
    </div>
  );
}

function Menu({ id, describedBy, value, onChange, options, onPreview }: EnumProps) {
  const selected = options.find((o) => o.value === value);
  return (
    <DropdownMenu.Root modal={false} onOpenChange={(open) => !open && onPreview?.(null)}>
      <DropdownMenu.Trigger asChild>
        <Button id={id} variant="outline" size="sm" aria-describedby={describedBy} className="min-w-40 justify-between font-normal">
          {selected?.label ?? value}
          <ChevronDown className="text-muted-foreground" />
        </Button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          align="end"
          sideOffset={4}
          className="z-50 max-h-(--radix-dropdown-menu-content-available-height) w-80 overflow-y-auto rounded-lg border bg-popover p-1 text-popover-foreground shadow-md"
        >
          <DropdownMenu.RadioGroup value={value} onValueChange={onChange}>
            {options.map((o) => (
              <DropdownMenu.RadioItem
                key={o.value}
                value={o.value}
                onFocus={() => onPreview?.(o.value)}
                className="relative flex cursor-default flex-col rounded-md py-1.5 pr-2 pl-8 outline-hidden select-none focus:bg-accent"
              >
                <DropdownMenu.ItemIndicator className="absolute top-2 left-2.5">
                  <Check className="size-3.5" />
                </DropdownMenu.ItemIndicator>
                <span className="text-sm">{o.label}</span>
                {o.description && <span className="text-xs text-muted-foreground">{o.description}</span>}
              </DropdownMenu.RadioItem>
            ))}
          </DropdownMenu.RadioGroup>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
