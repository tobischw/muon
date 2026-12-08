import { Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { draftFrom, openProfileBuilder, ownProfileKey, useModelProfileOptions, useOwnProfiles } from "@/features/providers";

/** The user's own model profiles: what each one uses now, with the builder to add or change one. */
export function OwnProfilesControl({ onEditJson }: { onEditJson: () => void }) {
  const own = useOwnProfiles();
  const options = useModelProfileOptions();
  return (
    <div className="flex flex-col gap-2">
      {own.profiles.length > 0 && (
        <ul className="flex flex-col divide-y rounded-md border">
          {own.profiles.map((profile) => (
            <li key={profile.id} className="flex items-center gap-2 py-2 pr-1.5 pl-3">
              <div className="min-w-0 flex-1">
                <div className="truncate text-sm">{profile.title}</div>
                <div className="truncate text-xs text-muted-foreground">{options.find((o) => o.id === ownProfileKey(profile.id))?.detail}</div>
              </div>
              <Button variant="ghost" size="icon-sm" aria-label={`Edit ${profile.title}`} onClick={() => openProfileBuilder(draftFrom(profile))}>
                <Pencil />
              </Button>
              <Button variant="ghost" size="icon-sm" aria-label={`Delete ${profile.title}`} onClick={() => void own.remove(profile.id)}>
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex gap-2">
        <Button variant="outline" size="sm" onClick={() => openProfileBuilder(draftFrom())}>
          <Plus />
          New profile
        </Button>
        <Button variant="ghost" size="sm" className="text-muted-foreground" onClick={onEditJson}>
          Edit in settings.json
        </Button>
      </div>
    </div>
  );
}
