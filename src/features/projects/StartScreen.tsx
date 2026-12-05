import { FolderOpen } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { MuonMark } from "@/features/brand";
import { useWorkspace } from "@/store/workspace";
import { NewProjectComposer } from "./NewProjectComposer";
import { openFolder } from "./open-folder";
import { RecentProjects } from "./RecentProjects";

/** Shown when no project tab is open: start something new from a prompt, or open what exists. */
export function StartScreen() {
  const defaults = useWorkspace((s) => s.settings?.defaults);
  const [options, setOptions] = useState(defaults);
  const [draft, setDraft] = useState("");
  if (!options) return null;

  return (
    <main className="flex h-full flex-col items-center overflow-y-auto px-4">
      <div className="my-auto flex w-full max-w-3xl flex-col gap-6 py-16 animate-fade-up">
        <MuonMark className="self-center" />
        <h1 className="px-4 text-center text-3xl font-semibold tracking-tight">Start a project</h1>
        <NewProjectComposer
          options={options}
          onOptionsChange={setOptions}
          draft={draft}
          onDraftChange={setDraft}
          placeholder="Describe the project"
          large
        />
        <div className="flex flex-col gap-1 px-4">
          <Button variant="ghost" onClick={() => void openFolder()} className="self-center text-muted-foreground">
            <FolderOpen className="size-4" />
            Open folder…
          </Button>
          <RecentProjects />
        </div>
      </div>
    </main>
  );
}
