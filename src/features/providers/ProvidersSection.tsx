import { useEffect, useState } from "react";
import { FolderOpen, Plus, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { SettingRow } from "@/features/preferences/SettingRow";
import { usePreferences } from "@/features/preferences/store";
import { api } from "@/lib/api";
import { revealInFinder } from "@/lib/os";
import { AddProviderDialog } from "./AddProviderDialog";
import { KEY_COMMAND_TTL_SETTING } from "./key-command";
import { ProviderRow } from "./ProviderRow";
import { useProviders } from "./store";
import { useProviderLimits } from "./use-provider-limits";

/**
 * Model providers and their keys. Keys are secrets kept by the engine, deliberately not in
 * settings.json; the commands that print keys are settings, so how long their keys are used shows
 * here once one is set.
 */
export function ProvidersSection() {
  const providers = useProviders((s) => s.providers);
  const error = useProviders((s) => s.error);
  const limits = useProviderLimits();
  const [adding, setAdding] = useState(false);

  useEffect(() => {
    void useProviders.getState().load();
  }, []);

  return (
    <div className="flex flex-col gap-1 py-2 pl-5">
      <SectionActions onAdd={() => setAdding(true)} />
      {error && <p className="selectable py-2 text-sm break-words text-destructive">{error}</p>}
      <ul className="flex flex-col divide-y">
        {providers.map((p) => (
          <ProviderRow key={p.id} provider={p} limits={limits[p.id]} />
        ))}
      </ul>
      {providers.some((p) => p.keyCommand) && <KeyCommandTtl />}
      {adding && <AddProviderDialog onClose={() => setAdding(false)} />}
    </div>
  );
}

function KeyCommandTtl() {
  const prefs = usePreferences((s) => s.prefs);
  const set = usePreferences((s) => s.set);
  useEffect(() => void usePreferences.getState().load(), []);
  const spec = prefs?.specs.find((s) => s.key === KEY_COMMAND_TTL_SETTING);
  if (!prefs || !spec) return null;
  return (
    <div className="-ml-5 border-t">
      <SettingRow
        spec={spec}
        value={prefs.values[spec.key]}
        onChange={(value) => void set(spec.key, value)}
        // A number never opens settings.json.
        onEditJson={() => {}}
        locked={prefs.locked.includes(spec.key)}
      />
    </div>
  );
}

function SectionActions({ onAdd }: { onAdd: () => void }) {
  const [reloading, setReloading] = useState(false);

  const reload = async () => {
    setReloading(true);
    await useProviders.getState().reload();
    setReloading(false);
  };

  const openFolder = () =>
    api.providersDir().then(revealInFinder, (err: unknown) => toast.error("Couldn't find the providers folder", { description: String(err) }));

  return (
    <div className="-ml-2.5 flex items-center gap-1 pb-1">
      <Button variant="ghost" size="sm" onClick={onAdd}>
        <Plus />
        Add provider…
      </Button>
      <Button variant="ghost" size="sm" onClick={() => void openFolder()} className="text-muted-foreground">
        <FolderOpen />
        Open folder
      </Button>
      <Button variant="ghost" size="sm" onClick={() => void reload()} disabled={reloading} className="text-muted-foreground">
        <RefreshCw className={reloading ? "animate-spin" : undefined} />
        Reload
      </Button>
    </div>
  );
}
