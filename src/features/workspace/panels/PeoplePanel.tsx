import { PanelMessage } from "@/features/inspector/PanelMessage";
import { People } from "@/features/multiplayer/PeoplePanel";
import { useActiveProject } from "../tabs-store";
import type { PanelProps } from "./types";

export function PeoplePanel({ params }: PanelProps<"people">) {
  const active = useActiveProject();
  const projectId = params.projectId ?? active;
  if (!projectId) return <PanelMessage>Open a project to see who's in it.</PanelMessage>;
  return <People key={projectId} projectId={projectId} />;
}
