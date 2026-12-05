import { NewThreadView } from "@/features/chat/NewThreadView";
import { useActiveProject } from "../tabs-store";
import { placePanel } from "../placement";
import type { PanelProps } from "./types";

/** Starts a thread, then turns into that thread's agent panel in the same spot. Or starts a new project and closes. */
export function NewThreadPanel(props: PanelProps<"newThread">) {
  const projectId = useActiveProject();
  if (!projectId) return null;

  const onCreated = (agentId: string) => {
    placePanel(props.containerApi, { kind: "agent", agentId }, { keep: true, position: { referencePanel: props.api.id, direction: "within" } });
    props.api.close();
  };
  return (
    <NewThreadView
      key={projectId}
      projectId={projectId}
      newProject={props.params.newProject ?? false}
      onNewProjectChange={(newProject) => props.api.updateParameters({ ...props.params, newProject })}
      onCreated={onCreated}
      onProjectCreated={() => props.api.close()}
    />
  );
}
