import { useMemo, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { openPreferencesAt } from "@/features/preferences/host";
import { usePreferences } from "@/features/preferences/store";
import { cn } from "@/lib/utils";
import { useWorkspace } from "@/store/workspace";
import { PROVIDERS } from "./model";
import { ModelPicker } from "./ModelPicker";
import {
  autoTitle,
  canSave,
  draftFromSummary,
  entryLabel,
  isOwnProfile,
  ownProfileKey,
  providersNeedingKeys,
  saveDraft,
  setTier,
  TIER_ROWS,
  tierPicks,
  toggleTier,
  type ProfileDraft,
  type TierName,
} from "./profile-builder";
import { closeProfileBuilder, useProfileBuilder } from "./profile-builder-store";
import { MODEL_PROFILE_SETTING } from "./profiles";
import { useProviders } from "./store";
import { useModelProfiles } from "./use-model-profiles";
import { useOwnProfiles } from "./use-own-profiles";

/** Builds a model profile: one model for each kind of work, from the providers that have a key. */
export function ProfileBuilderDialog() {
  const draft = useProfileBuilder((s) => s.draft);
  return (
    <Dialog open={draft !== null} onOpenChange={(open) => !open && closeProfileBuilder()}>
      {draft && <Builder initial={draft} />}
    </Dialog>
  );
}

function Builder({ initial }: { initial: ProfileDraft }) {
  const [draft, setDraft] = useState(initial);
  const [saving, setSaving] = useState(false);
  const providers = useProviders((s) => s.providers);
  const own = useOwnProfiles();
  const setPreference = usePreferences((s) => s.set);
  const summaries = useModelProfiles();
  const editing = initial.id !== null;
  // Profiles that work now, to copy as a start. Own profiles are edited, not copied.
  const starters = useMemo(
    () => summaries.filter((s) => !isOwnProfile(s.id) && [s.frontier, s.standard, s.fast].every((t) => t.needsKeys.length === 0 && t.model)),
    [summaries],
  );
  const needKeys = providersNeedingKeys(providers);

  const save = async () => {
    setSaving(true);
    const { profiles, saved } = saveDraft(own.profiles, draft, providers);
    await own.write(profiles);
    setSaving(false);
    if (useProfileBuilder.getState().select) await setPreference(MODEL_PROFILE_SETTING, ownProfileKey(saved.id));
    closeProfileBuilder();
  };

  return (
    <DialogContent className="gap-6 sm:max-w-2xl">
      <DialogHeader>
        <DialogTitle>{editing ? "Edit profile" : "New profile"}</DialogTitle>
        <DialogDescription>Pick a model for each kind of work. Agents choose the kind for each subagent.</DialogDescription>
      </DialogHeader>

      {!editing && starters.length > 0 && (
        <div className="-mt-2 flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-xs text-muted-foreground">Start from</span>
          {starters.map((s) => (
            <Chip key={s.id} small onClick={() => setDraft({ ...draftFromSummary(s, providers), title: draft.title })}>
              {s.title}
            </Chip>
          ))}
        </div>
      )}

      <div className="flex flex-col gap-5">
        {TIER_ROWS.map((row, index) => (
          <TierRow key={row.tier} title={row.title} hint={row.hint} level={TIER_ROWS.length - index} tier={row.tier} draft={draft} onChange={setDraft} />
        ))}
      </div>

      {needKeys.length > 0 && (
        <p className="text-xs text-muted-foreground">
          For more models, add a key for{" "}
          {needKeys.map((p, i) => (
            <span key={p.id}>
              {i > 0 && (i === needKeys.length - 1 ? " or " : ", ")}
              <button type="button" className="underline-offset-2 hover:text-foreground hover:underline" onClick={() => openPreferencesAt(PROVIDERS, p.id)}>
                {p.name}
              </button>
            </span>
          ))}
          .
        </p>
      )}

      <DialogFooter className="items-center sm:justify-between">
        <Input
          aria-label="Profile name"
          className="sm:max-w-64"
          placeholder={autoTitle(draft, providers)}
          value={draft.title}
          onChange={(e) => setDraft({ ...draft, title: e.target.value })}
        />
        <div className="flex gap-2">
          <Button variant="ghost" onClick={closeProfileBuilder}>
            Cancel
          </Button>
          <Button disabled={!canSave(draft) || saving} onClick={() => void save()}>
            {editing ? "Save" : "Add profile"}
          </Button>
        </div>
      </DialogFooter>
    </DialogContent>
  );
}

interface TierRowProps {
  title: string;
  hint: string;
  /** How much reasoning the tier gets, 1 to 3, drawn as bars. */
  level: number;
  tier: TierName;
  draft: ProfileDraft;
  onChange: (draft: ProfileDraft) => void;
}

function TierRow({ title, hint, level, tier, draft, onChange }: TierRowProps) {
  const models = useWorkspace((s) => s.models);
  const providers = useProviders((s) => s.providers);
  const picks = useMemo(() => tierPicks(providers, models, tier), [providers, models, tier]);
  const entries = draft.tiers[tier];
  const current = entries[0];
  // An entry no pick offers: a model picked from the full list, or one written in settings.json.
  const other = current !== undefined && !picks.some((p) => p.entry === current);

  return (
    <section className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <Level value={level} />
        <h3 className="text-sm font-medium">{title}</h3>
        <span className="truncate text-xs text-muted-foreground">{hint}</span>
      </div>
      <div className="flex flex-wrap gap-1.5">
        <Chip selected={entries.length === 0} onClick={() => onChange(setTier(draft, tier, []))}>
          Thread's provider
        </Chip>
        {picks.map((p) => (
          <Chip key={p.entry} selected={current === p.entry} detail={p.provider} onClick={() => onChange(toggleTier(draft, tier, p.entry))}>
            {p.label}
          </Chip>
        ))}
        {other && (
          <Chip selected detail={entries.length > 1 ? `+${entries.length - 1} more` : undefined} onClick={() => onChange(setTier(draft, tier, []))}>
            {entryLabel(current, models)}
          </Chip>
        )}
        <ModelPicker value={other ? current : ""} onChange={(id) => onChange(setTier(draft, tier, [id]))} offerAddKey={false}>
          <button
            type="button"
            className="rounded-full border border-dashed px-3 py-1 text-sm text-muted-foreground hover:border-foreground/40 hover:text-foreground"
          >
            Other model…
          </button>
        </ModelPicker>
      </div>
    </section>
  );
}

interface ChipProps {
  selected?: boolean;
  small?: boolean;
  /** Muted text after the label, e.g. the provider. */
  detail?: string;
  onClick: () => void;
  children: ReactNode;
}

function Chip({ selected = false, small = false, detail, onClick, children }: ChipProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={cn(
        "inline-flex items-baseline gap-1.5 rounded-full border transition-colors",
        small ? "px-2.5 py-0.5 text-xs" : "px-3 py-1 text-sm",
        selected ? "border-foreground bg-foreground text-background" : "hover:border-foreground/40",
      )}
    >
      {children}
      {detail && <span className={cn("text-xs", selected ? "opacity-70" : "text-muted-foreground")}>{detail}</span>}
    </button>
  );
}

/** Three bars, `value` of them filled, like a signal meter. */
function Level({ value }: { value: number }) {
  return (
    <span aria-hidden className="flex h-3 items-end gap-0.5">
      {[1, 2, 3].map((bar) => (
        <span key={bar} className={cn("w-1 rounded-[1px]", bar <= value ? "bg-foreground" : "bg-border")} style={{ height: `${bar * 4}px` }} />
      ))}
    </span>
  );
}
