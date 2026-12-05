import { useEffect, useState } from "react";
import type { DockviewGroupPanel } from "dockview-react";
import { isPanelParams, type PanelParams } from "./panels";

/** The params of the group's front tab, kept current as tabs switch. */
export function useActiveParams(group: DockviewGroupPanel): PanelParams | null {
  const [params, setParams] = useState(() => paramsOf(group));
  useEffect(() => {
    setParams(paramsOf(group));
    const sub = group.api.onDidActivePanelChange(() => setParams(paramsOf(group)));
    return () => sub.dispose();
  }, [group]);
  return params;
}

function paramsOf(group: DockviewGroupPanel): PanelParams | null {
  const params = group.activePanel?.params;
  return isPanelParams(params) ? params : null;
}
