import { useEffect } from "react";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { ProjectOverview } from "@/features/project/ProjectOverview";
import { useWorkspace } from "@/store/workspace";
import { useActiveProject } from "../tabs-store";
import type { PanelProps } from "./types";

export function ProjectPanel({ params, api }: PanelProps<"project">) {
  const active = useActiveProject();
  const projectId = params.projectId ?? active;
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name);

  useEffect(() => {
    if (name) api.setTitle(name);
  }, [api, name]);

  if (!projectId) return <PanelMessage>Open a project to see its overview.</PanelMessage>;
  return <ProjectOverview key={projectId} projectId={projectId} />;
}
