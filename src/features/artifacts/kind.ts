// Artifact paths: `artifact:` files kept with the thread. They preview like any other file.
import { ARTIFACT_PREFIX } from "@/lib/protocol";

export { previewKind as artifactKind } from "@/features/preview/kind";

/**
 * Artifacts share one quiet visual language: dashed lines where other things are
 * solid, the artifact badge, and this hint.
 */
export const ARTIFACT_HINT = "Session artifact · not saved to your project";

/** The path without the `artifact:` prefix, e.g. `shots/home.png`. */
export function artifactLabel(path: string): string {
  return path.startsWith(ARTIFACT_PREFIX) ? path.slice(ARTIFACT_PREFIX.length) : path;
}

/** Images agents saved with the `screenshot` tool live under `artifact:screenshots/`. */
export function isScreenshotArtifact(path: string): boolean {
  return path.startsWith(`${ARTIFACT_PREFIX}screenshots/`);
}
