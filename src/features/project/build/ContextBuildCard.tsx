import type { ContextBuild } from "../use-context-build";
import { BuildingCard } from "./BuildingCard";
import { EndedCard, SavedCard } from "./BuildOutcome";

/** The card for the project's latest context build, in whichever state it is. */
export function ContextBuildCard({ build, onDismiss }: { build: ContextBuild; onDismiss: () => void }) {
  switch (build.card) {
    case "building":
      return <BuildingCard agent={build.agent} progress={build.progress} />;
    case "saved":
      return <SavedCard agent={build.agent} progress={build.progress} />;
    case "ended":
      return <EndedCard agent={build.agent} progress={build.progress} onDismiss={onDismiss} />;
  }
}
