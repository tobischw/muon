// Where a shared project's people's pictures come from: the host it runs on.
import { useCallback } from "react";
import type { MemberInfo, ProjectId } from "@/lib/protocol";
import { pictureUrl } from "./avatar";
import { useComputer } from "./use-people";

/** A member's picture address in `projectId`, from its host; null for someone without one. */
export function usePictureOf(projectId: ProjectId | null | undefined): (member: Pick<MemberInfo, "avatar"> | null | undefined) => string | null {
  const runner = useComputer(projectId)?.runner.id;
  return useCallback((member) => pictureUrl(runner, member?.avatar), [runner]);
}
