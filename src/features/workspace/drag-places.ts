// Where the user drags a panel wins: the next panel of its kind opens in the area it was dropped
// in (see panel-places). Only the user's drags count, not panels Muon moves itself.
import type { DockviewApi } from "dockview-react";
import { rememberPlace } from "./panel-places";
import { groupArea, homeArea, paramsOf } from "./placement";

export function rememberDraggedPlaces(api: DockviewApi): { dispose(): void } {
  // The panel whose tab the user is dragging, until it lands or the drag ends.
  let dragged: string | null = null;
  const forget = () => (dragged = null);
  const subscriptions = [
    api.onWillDragPanel((e) => {
      dragged = e.panel.id;
      window.addEventListener("dragend", forget, { once: true });
    }),
    api.onDidMovePanel(({ panel, to }) => {
      if (panel.id !== dragged) return;
      forget();
      const params = paramsOf(panel);
      if (params) rememberPlace(params, groupArea(to), homeArea(params));
    }),
  ];
  return {
    dispose: () => {
      subscriptions.forEach((s) => s.dispose());
      window.removeEventListener("dragend", forget);
    },
  };
}
