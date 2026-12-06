import { Check } from "lucide-react";
import type { SharingPreset } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { Choice } from "./Choice";
import { EXPIRY_OPTIONS, TURN_MODE_LABEL } from "./invites";
import { INVITE_ROLES, ROLE_LABEL, ROLE_LINE } from "./people";
import { BUDGET_OPTIONS, FLOOR_LABEL, type ShareForm, USES_OPTIONS, usesLabel, withValue } from "./share-presets";

const ROLE_OPTIONS = INVITE_ROLES.map((value) => ({ value, label: ROLE_LABEL[value] }));
const EXPIRY_CHOICES = EXPIRY_OPTIONS.map((o) => ({ value: String(o.ms), label: o.label }));
const TURN_CHOICES = (["members", "host"] as const).map((value) => ({ value, label: TURN_MODE_LABEL[value] }));
const FLOOR_CHOICES = (["autoEdit", "ask"] as const).map((value) => ({ value, label: FLOOR_LABEL[value] }));

/** The presets, one line each; picking one fills in the whole dialog. */
export function PresetList({ presets, selected, onPick }: { presets: readonly SharingPreset[]; selected: string | null; onPick: (preset: SharingPreset) => void }) {
  return (
    <div role="radiogroup" aria-label="How to share" className="-mx-2 flex flex-col">
      {presets.map((preset) => {
        const on = preset.id === selected;
        return (
          <button
            key={preset.id}
            type="button"
            role="radio"
            aria-checked={on}
            onClick={() => onPick(preset)}
            className="flex min-w-0 items-center gap-2.5 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent"
          >
            <Check className={cn("size-3.5 shrink-0", !on && "invisible")} />
            <span className="shrink-0">{preset.title}</span>
            <span className="min-w-0 truncate text-muted-foreground">{preset.description}</span>
          </button>
        );
      })}
    </div>
  );
}

interface AdjustFieldsProps {
  form: ShareForm;
  onChange: (patch: Partial<ShareForm>) => void;
  /** A first share also sets whose keys pay and what waits for approval. */
  firstShare: boolean;
}

/** The dialog's fields, as a preset filled them; rows of the dialog's two-column grid. */
export function AdjustFields({ form, onChange, firstShare }: AdjustFieldsProps) {
  const uses = withValue(USES_OPTIONS, form.uses).map((n) => ({ value: String(n), label: usesLabel(n) }));
  const budgets = withValue(BUDGET_OPTIONS, form.dailyBudget).map((n) => ({ value: String(n), label: `$${n}` }));
  return (
    <>
      <span className="text-muted-foreground">Role</span>
      <div className="flex min-w-0 items-center gap-3">
        <Choice label="Role" value={form.role} options={ROLE_OPTIONS} onChange={(role) => onChange({ role })} />
        <span className="text-muted-foreground">{ROLE_LINE[form.role]}</span>
      </div>
      <span className="text-muted-foreground">Expires</span>
      <Choice label="Expires" value={String(form.expires)} options={EXPIRY_CHOICES} onChange={(v) => onChange({ expires: Number(v) })} />
      <span className="text-muted-foreground">For</span>
      <Choice label="For" value={String(form.uses)} options={uses} onChange={(v) => onChange({ uses: Number(v) })} />
      {firstShare && (
        <>
          <span className="text-muted-foreground">Turns use</span>
          <Choice label="Turns use" value={form.turns} options={TURN_CHOICES} onChange={(turns) => onChange({ turns })} />
          {form.turns === "host" && (
            <>
              <span className="text-muted-foreground">Daily budget</span>
              <Choice label="Daily budget per person" value={String(form.dailyBudget)} options={budgets} onChange={(v) => onChange({ dailyBudget: Number(v) })} />
            </>
          )}
          <span className="text-muted-foreground">Waits for approval</span>
          <Choice label="Waits for approval" value={form.floor === "ask" ? "ask" : "autoEdit"} options={FLOOR_CHOICES} onChange={(floor) => onChange({ floor })} />
        </>
      )}
    </>
  );
}
