import type { IDockviewPanelProps } from "dockview-react";
import type { PanelKind, SpecOf, TabFlags } from "../panels";

/** Props of the dock component for one panel kind. */
export type PanelProps<K extends PanelKind> = IDockviewPanelProps<SpecOf<K> & TabFlags>;

/** Keeps a preview panel open, so the next preview doesn't replace it. */
export function keep<K extends PanelKind>(props: PanelProps<K>): void {
  if (props.params.preview) props.api.updateParameters({ ...props.params, preview: false });
}
