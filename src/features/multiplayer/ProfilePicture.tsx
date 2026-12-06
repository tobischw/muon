import { useEffect, useRef, useState, type DragEvent } from "react";
import { Button } from "@/components/ui/button";
import { base64Of } from "@/features/chat/attachments/read";
import { usePreferences } from "@/features/preferences/store";
import { api } from "@/lib/api";
import type { Profile } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { pictureUrl } from "./avatar";
import { PersonAvatar } from "./PersonAvatar";
import { PICTURE_TYPES, pictureFile, pictureFileProblem } from "./profile";

const NAME = "multiplayer.name";

/**
 * Your picture, at the top of Settings → Multiplayer: choose an image or drop one here, or remove
 * it. Muon crops it to a square and makes it small before anyone sees it.
 */
export function ProfilePicture() {
  const name = usePreferences((s) => s.prefs?.values[NAME]);
  const [profile, setProfile] = useState<Profile | null>(null);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void api.profile().then(setProfile, (err) => setError(String(err)));
  }, []);

  const change = (run: () => Promise<Profile>) => {
    setBusy(true);
    setError(null);
    run()
      .then(setProfile, (err) => setError(String(err)))
      .finally(() => setBusy(false));
  };
  const take = (files: readonly File[]) => {
    const file = pictureFile(files);
    if (!file) return;
    const problem = pictureFileProblem(file);
    if (problem) return setError(problem);
    change(async () => api.setProfilePicture(await base64Of(file)));
  };
  const drop = (event: DragEvent) => {
    event.preventDefault();
    setDragging(false);
    take([...event.dataTransfer.files]);
  };

  return (
    <div
      onDragOver={(event) => {
        event.preventDefault();
        setDragging(true);
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={drop}
      className={cn("flex items-center gap-4 rounded-lg py-4 pr-2 pl-5", dragging && "ring-1 ring-border")}
    >
      <PersonAvatar name={typeof name === "string" && name.trim() ? name : "You"} picture={pictureUrl("local", profile?.picture)} size="lg" title="Your picture" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="font-medium">Your picture</span>
        <p className="text-sm text-muted-foreground">People in shared projects see it beside your name. Drop an image here, or choose one.</p>
        {error && <p className="text-sm text-status-failed">{error}</p>}
      </div>
      <div className="flex shrink-0 gap-1.5">
        <Button size="sm" variant="outline" disabled={busy} onClick={() => input.current?.click()}>
          Choose…
        </Button>
        {profile?.picture && (
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => change(api.removeProfilePicture)}>
            Remove
          </Button>
        )}
      </div>
      <input
        ref={input}
        type="file"
        accept={PICTURE_TYPES.join(",")}
        hidden
        onChange={(event) => {
          take([...(event.target.files ?? [])]);
          event.target.value = "";
        }}
      />
    </div>
  );
}
