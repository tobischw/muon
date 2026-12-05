import { useEffect, useMemo, useRef, useState, type ReactNode, type Ref } from "react";
import { Check, Plus } from "lucide-react";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { openPreferencesAt } from "@/features/preferences/host";
import type { ModelInfo, ProviderSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useWorkspace } from "@/store/workspace";
import { DEFAULT_PROVIDER_ID, FILTER_THRESHOLD, findModel, groupByProvider, isModel, PROVIDERS, withoutModels } from "./model";
import { frequentModels, useModelUsage } from "./model-usage";
import { useProviders } from "./store";

interface ModelPickerProps {
  /** The stored model id, qualified or bare. */
  value: string;
  onChange: (id: string) => void;
  /** Also accept a typed id that isn't listed. */
  allowCustom?: boolean;
  /** Models without a key offer "Add key", which opens Settings. Otherwise they can't be picked. */
  offerAddKey?: boolean;
  align?: "start" | "end";
  /** Shown below the list, e.g. a related setting. */
  footer?: ReactNode;
  /** The trigger: one element, given the popover's trigger props. */
  children: ReactNode;
}

/** Models grouped by provider, with a filter once the list gets long. */
export function ModelPicker({
  value,
  onChange,
  allowCustom = false,
  offerAddKey = true,
  align = "start",
  footer,
  children,
}: ModelPickerProps) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  const pick = (id: string) => {
    onChange(id);
    setOpen(false);
  };
  const addKey = () => {
    setOpen(false);
    openPreferencesAt(PROVIDERS);
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>{children}</PopoverTrigger>
      <PopoverContent
        align={align}
        className="w-80 p-0"
        // Without a filter field nothing in the list is tabbable; focus the list so arrow keys work.
        onOpenAutoFocus={(e) => {
          if (root.current?.querySelector("input")) return;
          e.preventDefault();
          root.current?.focus();
        }}
      >
        <ModelList rootRef={root} value={value} allowCustom={allowCustom} onPick={pick} onAddKey={offerAddKey ? addKey : undefined} />
        {footer}
      </PopoverContent>
    </Popover>
  );
}

interface ModelListProps {
  rootRef: Ref<HTMLDivElement>;
  value: string;
  allowCustom: boolean;
  onPick: (id: string) => void;
  onAddKey: (() => void) | undefined;
}

function ModelList({ rootRef, value, allowCustom, onPick, onAddKey }: ModelListProps) {
  const models = useWorkspace((s) => s.models);
  const groups = useMemo(() => groupByProvider(models), [models]);
  const [query, setQuery] = useState("");
  const custom = allowCustom ? query.trim() : "";
  const current = findModel(models, value);
  const unlisted = useUnlistedProviders(models);
  const uses = useModelUsage((s) => s.uses);
  // While filtering, every model stays in its provider's group; otherwise the most used lead.
  const frequent = useMemo(() => (query ? [] : frequentModels(uses, models)), [query, uses, models]);
  const listed = useMemo(() => withoutModels(groups, frequent), [groups, frequent]);

  return (
    <Command ref={rootRef} tabIndex={-1} loop defaultValue={current?.id} className="outline-none">
      {(allowCustom || models.length > FILTER_THRESHOLD) && (
        <CommandInput placeholder={allowCustom ? "Filter, or type a model id" : "Filter models"} value={query} onValueChange={setQuery} />
      )}
      <CommandList className="max-h-96">
        <CommandEmpty className="py-4 text-center text-sm text-muted-foreground">No models</CommandEmpty>
        {frequent.length > 0 && (
          <CommandGroup heading="Most used">
            {frequent.map((m) => (
              <ModelItem key={m.id} model={m} selected={m === current} onPick={onPick} onAddKey={onAddKey} showProvider />
            ))}
          </CommandGroup>
        )}
        {listed.map((group) => (
          <CommandGroup key={group.providerId} heading={group.provider}>
            {group.models.map((m) => (
              <ModelItem key={m.id} model={m} selected={m === current} onPick={onPick} onAddKey={onAddKey} />
            ))}
          </CommandGroup>
        ))}
        {onAddKey && unlisted.length > 0 && (
          <CommandGroup heading="Connect a provider">
            {unlisted.map((p) => (
              <CommandItem key={p.id} value={`connect:${p.id}`} keywords={[p.name]} onSelect={onAddKey}>
                <Plus className="size-4 text-muted-foreground" />
                <span className="flex-1 truncate">{p.name}</span>
                <span className="shrink-0 text-xs text-muted-foreground">Add key</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {custom && !models.some((m) => isModel(m, custom)) && (
          <CommandGroup>
            <CommandItem value={`custom:${custom}`} forceMount onSelect={() => onPick(custom)}>
              <span className="truncate">
                Use <span className="font-mono">{custom}</span>
              </span>
            </CommandItem>
          </CommandGroup>
        )}
      </CommandList>
    </Command>
  );
}

/**
 * Providers with no models to show: their list comes from their API, which needs a key first.
 * Listed so they can be found from the picker, not only in Settings.
 */
function useUnlistedProviders(models: ModelInfo[]): ProviderSummary[] {
  const providers = useProviders((s) => s.providers);
  const load = useProviders((s) => s.load);
  useEffect(() => void load(), [load]);
  return useMemo(
    () => providers.filter((p) => !p.error && !models.some((m) => m.providerId === p.id)),
    [providers, models],
  );
}

interface ModelItemProps {
  model: ModelInfo;
  selected: boolean;
  onPick: (id: string) => void;
  onAddKey: (() => void) | undefined;
  /** Outside its provider's group, the row says which provider it is. */
  showProvider?: boolean;
}

function ModelItem({ model, selected, onPick, onAddKey, showProvider = false }: ModelItemProps) {
  const { available } = model;
  return (
    <CommandItem
      value={model.id}
      keywords={[model.label, model.provider]}
      disabled={!available && !onAddKey}
      onSelect={() => (available ? onPick(model.id) : onAddKey?.())}
    >
      <Check className={cn("mt-0.5 size-4 self-start", !selected && "invisible")} />
      <span className={cn("flex min-w-0 flex-1 flex-col", !available && "opacity-50")}>
        <span className="truncate">{model.label}</span>
        {model.note && <span className="text-xs text-muted-foreground">{model.note}</span>}
      </span>
      {showProvider && <span className="shrink-0 text-xs text-muted-foreground">{model.provider}</span>}
      {!available && onAddKey && <span className="shrink-0 text-xs text-muted-foreground">Add key</span>}
    </CommandItem>
  );
}

/**
 * A model's name for a trigger; the provider shows, quietly, only when it isn't the default one.
 * `providerClassName` lets a tight toolbar hide the provider, e.g. behind a container query.
 */
export function ModelName({ id, providerClassName }: { id: string; providerClassName?: string }) {
  const model = useWorkspace((s) => findModel(s.models, id));
  if (!model) return <span className="truncate">{id}</span>;
  return (
    // Centered, not baseline-aligned: both parts share a font size, and the truncating label clips
    // its overflow, which engines don't agree on a baseline for.
    <span className="flex min-w-0 items-center gap-1.5">
      {model.providerId !== DEFAULT_PROVIDER_ID && (
        <span className={cn("shrink-0 font-normal text-muted-foreground", providerClassName)}>{model.provider}</span>
      )}
      <span className="truncate">{model.label}</span>
    </span>
  );
}
