import { useState } from "react";
import { folderScene } from "@/features/brand";
import { openFolder } from "@/features/projects/open-folder";
import { useWorkspace } from "@/store/workspace";
import { StepLayout } from "./StepLayout";

/** Step 3, optional: open a first project. */
export function FolderStep({ onDone, onBack }: { onDone: () => void; onBack: () => void }) {
  const [picking, setPicking] = useState(false);

  const pick = async () => {
    setPicking(true);
    const before = useWorkspace.getState().projects;
    try {
      await openFolder();
    } finally {
      setPicking(false);
    }
    // A cancelled picker or a failed add leaves the project list untouched.
    if (useWorkspace.getState().projects !== before) onDone();
  };

  return (
    <StepLayout
      art={folderScene}
      title="Open a project"
      hint="Pick a folder. Git repos get one branch per thread."
      primary={{ label: "Open folder", onClick: () => void pick(), disabled: picking }}
      secondary={{ label: "Later", onClick: onDone, disabled: picking }}
      onBack={onBack}
    />
  );
}
