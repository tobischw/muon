import { Button } from "@/components/ui/button";
import type { JsonValue } from "@/lib/protocol";
import { jsonSummary } from "../model";

/** A structured setting, read-only here: what it holds in a few words, and a way to edit it. */
export function JsonSummary({ value, onEdit }: { value: JsonValue | undefined; onEdit: () => void }) {
  return (
    <div className="flex items-center gap-3">
      <span className="text-sm text-muted-foreground">{jsonSummary(value)}</span>
      <Button variant="outline" size="sm" onClick={onEdit}>
        Edit in settings.json
      </Button>
    </div>
  );
}
