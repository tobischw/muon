// The input nodes. Each reads its value through the widget (edit, submitted value, or its own) by id.
import { Check, ChevronDown } from "lucide-react";
import { DropdownMenu, Slider } from "radix-ui";
import { useId, type ChangeEvent, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import type { WidgetNode } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { OptionRow } from "@/features/chat/items/QuestionForm";
import { BooleanControl } from "@/features/preferences/controls/BooleanControl";
import { useWidget } from "./context";
import { formatReading } from "./format";
import { choiceValue, selectValue, sliderValue, textValue, toggleValue } from "./values";

type NodeOf<T extends WidgetNode["type"]> = Extract<WidgetNode, { type: T }>;

/** Sent values stay at full contrast: read-only, not disabled-looking. */
const READ_ONLY = "disabled:cursor-default disabled:opacity-100";

interface FieldProps {
  label: string | null;
  labelId: string;
  htmlFor?: string;
  /** Beside the label, e.g. a slider's reading. */
  aside?: ReactNode;
  /** Label and control on one line (a switch). */
  inline?: boolean;
  children: ReactNode;
}

/** An input with its label. A fieldset, so a sent widget disables every control inside at once. */
function Field({ label, labelId, htmlFor, aside, inline = false, children }: FieldProps) {
  const { readOnly } = useWidget();
  const head = (label || aside) && (
    <div className="flex items-baseline justify-between gap-3">
      {label && (
        <label id={labelId} htmlFor={htmlFor} className="text-sm font-medium">
          {label}
        </label>
      )}
      {aside}
    </div>
  );
  return (
    <fieldset disabled={readOnly} data-widget-input className={cn("flex min-w-0", inline ? "items-center justify-between gap-3" : "flex-col gap-1.5")}>
      {head}
      {children}
    </fieldset>
  );
}

export function ChoiceInput({ node }: { node: NodeOf<"choice"> }) {
  const { raw, setValue } = useWidget();
  const labelId = useId();
  const value = choiceValue(node, raw(node.id));
  const multi = node.multiple ?? false;
  const pick = (label: string) =>
    setValue(node.id, multi ? (value.includes(label) ? value.filter((l) => l !== label) : [...value, label]) : [label]);

  return (
    <Field label={node.label} labelId={labelId}>
      <div role={multi ? "group" : "radiogroup"} aria-labelledby={node.label ? labelId : undefined} className="flex flex-col gap-1.5">
        {node.options.map((option) => (
          <OptionRow
            key={option.label}
            multi={multi}
            checked={value.includes(option.label)}
            label={option.label}
            description={option.description}
            onSelect={() => pick(option.label)}
          />
        ))}
      </div>
    </Field>
  );
}

export function ToggleInput({ node }: { node: NodeOf<"toggle"> }) {
  const { raw, setValue } = useWidget();
  const id = useId();
  const labelId = useId();
  return (
    <Field label={node.label} labelId={labelId} htmlFor={id} inline>
      <BooleanControl id={id} labelId={labelId} value={toggleValue(node, raw(node.id))} onChange={(on) => setValue(node.id, on)} />
    </Field>
  );
}

export function SliderInput({ node }: { node: NodeOf<"slider"> }) {
  const { raw, setValue, readOnly } = useWidget();
  const labelId = useId();
  const value = sliderValue(node, raw(node.id));
  const reading = <span className="text-sm text-muted-foreground tabular-nums">{formatReading(value, node.unit)}</span>;

  return (
    <Field label={node.label} labelId={labelId} aside={reading}>
      <Slider.Root
        min={node.min}
        max={node.max}
        step={node.step ?? 1}
        value={[value]}
        onValueChange={([next]) => setValue(node.id, next)}
        disabled={readOnly}
        className="relative flex h-5 w-full touch-none items-center select-none"
      >
        <Slider.Track className="relative h-1 grow overflow-hidden rounded-full bg-muted">
          <Slider.Range className="absolute h-full bg-foreground" />
        </Slider.Track>
        <Slider.Thumb
          aria-labelledby={labelId}
          className="block size-4 rounded-full border border-foreground/50 bg-background shadow-sm transition-shadow outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        />
      </Slider.Root>
    </Field>
  );
}

export function SelectInput({ node }: { node: NodeOf<"select"> }) {
  const { raw, setValue } = useWidget();
  const labelId = useId();
  const value = selectValue(node, raw(node.id));
  return (
    <Field label={node.label} labelId={labelId}>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger asChild>
          <Button variant="outline" size="sm" aria-labelledby={labelId} className={cn("w-full max-w-72 justify-between font-normal", READ_ONLY)}>
            <span className="truncate">{value}</span>
            <ChevronDown className="text-muted-foreground" />
          </Button>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content
            align="start"
            sideOffset={4}
            className="z-50 max-h-(--radix-dropdown-menu-content-available-height) min-w-(--radix-dropdown-menu-trigger-width) overflow-y-auto rounded-lg border bg-popover p-1 text-popover-foreground shadow-md"
          >
            <DropdownMenu.RadioGroup value={value} onValueChange={(next) => setValue(node.id, next)}>
              {node.options.map((option) => (
                <DropdownMenu.RadioItem
                  key={option}
                  value={option}
                  className="relative flex cursor-default items-center rounded-md py-1.5 pr-2 pl-8 text-sm outline-hidden select-none focus:bg-accent"
                >
                  <DropdownMenu.ItemIndicator className="absolute left-2.5">
                    <Check className="size-3.5" />
                  </DropdownMenu.ItemIndicator>
                  {option}
                </DropdownMenu.RadioItem>
              ))}
            </DropdownMenu.RadioGroup>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </Field>
  );
}

export function TextInput({ node }: { node: NodeOf<"text_input"> }) {
  const { raw, setValue } = useWidget();
  const id = useId();
  const labelId = useId();
  const props = {
    id,
    value: textValue(node, raw(node.id)),
    placeholder: node.placeholder ?? undefined,
    onChange: (e: ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => setValue(node.id, e.target.value),
    className: cn("bg-background", READ_ONLY),
  };
  return (
    <Field label={node.label} labelId={labelId} htmlFor={id}>
      {node.multiline ? <Textarea {...props} /> : <Input {...props} />}
    </Field>
  );
}
