import { ChevronDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ModelName, ModelPicker } from "@/features/providers";
import type { ControlProps } from "./types";

/** A model id: any string, suggested from every provider's models. */
export function ModelControl({ id, describedBy, value, onChange }: ControlProps<string>) {
  return (
    <ModelPicker value={value} onChange={onChange} allowCustom align="end">
      <Button id={id} variant="outline" size="sm" aria-describedby={describedBy} className="max-w-72 min-w-40 justify-between font-normal">
        <ModelName id={value} />
        <ChevronDown className="text-muted-foreground" />
      </Button>
    </ModelPicker>
  );
}
