import { PanelMessage } from "@/features/inspector/PanelMessage";
import { SkillFileView } from "@/features/skills/SkillFileView";
import { SkillsView } from "@/features/skills/SkillsView";
import { useActiveProject } from "../tabs-store";
import type { PanelProps } from "./types";

export function SkillsPanel({ params }: PanelProps<"skills">) {
  const active = useActiveProject();
  const projectId = params.projectId ?? active;
  if (!projectId) return <PanelMessage>Open a project to see its skills.</PanelMessage>;
  return <SkillsView key={projectId} projectId={projectId} />;
}

/** One skill's SKILL.md; a preview tab until kept. */
export function SkillPanel({ params }: PanelProps<"skill">) {
  return <SkillFileView key={params.path} projectId={params.projectId} path={params.path} />;
}
