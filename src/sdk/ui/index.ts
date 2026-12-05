// ui.js: Muon's standard web components. See ui.d.ts for usage.
import { ensureStyles } from "../shared/runtime";
import { MuonButton } from "./button";
import { MuonCode } from "./code";
import { MuonDialog } from "./dialog";
import { MuonInput } from "./input";
import { MuonMarkdown } from "./markdown";
import { MuonMenu, MuonMenuItem } from "./menu";
import { MuonSelect } from "./select";
import { MuonStatus } from "./status";
import { MuonSwitch } from "./switch";
import { MuonTooltip } from "./tooltip";

export const ELEMENTS = {
  "muon-button": MuonButton,
  "muon-input": MuonInput,
  "muon-select": MuonSelect,
  "muon-switch": MuonSwitch,
  "muon-dialog": MuonDialog,
  "muon-menu": MuonMenu,
  "muon-menu-item": MuonMenuItem,
  "muon-tooltip": MuonTooltip,
  "muon-status": MuonStatus,
  "muon-markdown": MuonMarkdown,
  "muon-code": MuonCode,
} as const;

ensureStyles();
for (const [name, element] of Object.entries(ELEMENTS)) {
  if (!customElements.get(name)) customElements.define(name, element);
}

export { MuonButton, MuonCode, MuonDialog, MuonInput, MuonMarkdown, MuonMenu, MuonMenuItem, MuonSelect, MuonStatus, MuonSwitch, MuonTooltip };
