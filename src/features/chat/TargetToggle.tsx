import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";

interface TargetToggleProps {
  projectName: string;
  newProject: boolean;
  onChange: (newProject: boolean) => void;
}

/** Where a new thread goes: this project, or a brand-new one. */
export function TargetToggle({ projectName, newProject, onChange }: TargetToggleProps) {
  return (
    <Tabs value={newProject ? "new" : "this"} onValueChange={(v) => onChange(v === "new")}>
      <TabsList>
        <TabsTrigger value="this" className="max-w-48 px-3">
          <span className="truncate">{projectName}</span>
        </TabsTrigger>
        <TabsTrigger value="new" className="px-3">
          New project
        </TabsTrigger>
      </TabsList>
    </Tabs>
  );
}
