import { createElement, useCallback, type FunctionComponent } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { PaneBoundary } from "@/app/PaneBoundary";
import { PanelVisibilityContext, type VisibilityListener } from "@/lib/panel-visibility";
import type { PanelKind } from "../panels";
import { AgentPanel } from "./AgentPanel";
import { ArtifactPanel, ArtifactsPanel } from "./ArtifactPanels";
import { BrowserPanel } from "./BrowserPanel";
import { ChangesPanel } from "./ChangesPanel";
import { DiffPanel } from "./DiffPanel";
import { ExtensionPanel } from "./ExtensionPanel";
import { FilePanel } from "./FilePanel";
import { FileTreePanel } from "./FileTreePanel";
import { GitDiffPanel, GitPanel } from "./GitPanels";
import { NewThreadPanel } from "./NewThreadPanel";
import { PeoplePanel } from "./PeoplePanel";
import { ProcessesPanel, ProcessPanel, TerminalPanel } from "./ProcessPanels";
import { ProjectPanel } from "./ProjectPanel";
import { SearchPanel } from "./SearchPanel";
import { SkillPanel, SkillsPanel } from "./SkillsPanels";
import { TeamPanel } from "./TeamPanel";
import { ThreadsPanel } from "./ThreadsPanel";

const COMPONENTS: Record<PanelKind, FunctionComponent<IDockviewPanelProps>> = {
  threads: ThreadsPanel,
  fileTree: FileTreePanel,
  newThread: NewThreadPanel,
  agent: AgentPanel,
  project: ProjectPanel,
  people: PeoplePanel,
  team: TeamPanel,
  changes: ChangesPanel,
  git: GitPanel,
  skills: SkillsPanel,
  skill: SkillPanel,
  gitDiff: GitDiffPanel,
  file: FilePanel,
  diff: DiffPanel,
  search: SearchPanel,
  artifact: ArtifactPanel,
  artifacts: ArtifactsPanel,
  processes: ProcessesPanel,
  process: ProcessPanel,
  terminal: TerminalPanel,
  extension: ExtensionPanel,
  browser: BrowserPanel,
};

/** A crash in one panel shows an error in that panel only; the rest of the dock keeps working. */
function withBoundary(Panel: FunctionComponent<IDockviewPanelProps>): FunctionComponent<IDockviewPanelProps> {
  const Bounded = (props: IDockviewPanelProps) => {
    const subscribe = useCallback(
      (listener: VisibilityListener) => {
        const sub = props.api.onDidVisibilityChange(({ isVisible }) => listener(isVisible));
        return () => sub.dispose();
      },
      [props.api],
    );
    return createElement(
      PanelVisibilityContext.Provider,
      { value: subscribe },
      createElement(PaneBoundary, null, createElement(Panel, props)),
    );
  };
  Bounded.displayName = `Bounded(${Panel.name})`;
  return Bounded;
}

/** Dock components by panel kind. Each component narrows its own params. */
export const PANEL_COMPONENTS = Object.fromEntries(
  Object.entries(COMPONENTS).map(([kind, Panel]) => [kind, withBoundary(Panel)]),
) as Record<PanelKind, FunctionComponent<IDockviewPanelProps>>;
