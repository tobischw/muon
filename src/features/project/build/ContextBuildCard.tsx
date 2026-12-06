import type { ProjectAccess } from "../project-access";
import type { ContextBuild } from "../use-context-build";
import { BuildingCard } from "./BuildingCard";
import { EndedCard, SavedCard } from "./BuildOutcome";

interface ContextBuildCardProps {
  build: ContextBuild;
  access: ProjectAccess;
  onDismiss: () => void;
}

/** The card for the project's latest context build, in whichever state it is. */
export function ContextBuildCard({ build, access, onDismiss }: ContextBuildCardProps) {
  switch (build.card) {
    case "building":
      return <BuildingCard agent={build.agent} progress={build.progress} canStop={access.stopBuild} />;
    case "saved":
      return <SavedCard agent={build.agent} progress={build.progress} />;
    case "ended":
      return <EndedCard agent={build.agent} progress={build.progress} canRetry={access.buildContext} onDismiss={onDismiss} />;
  }
}
