import { useMemo, useState } from "react";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { threadAgents } from "@/features/artifacts/touches";
import { ImageLightbox, type LightboxImage } from "./ImageLightbox";
import { formatTarget, threadScreenshots, type Screenshot } from "./screenshots";

function screenshotImage(shot: Screenshot): LightboxImage {
  return { agentId: shot.agentId, path: shot.path, caption: formatTarget(shot.target), detail: shot.size, at: shot.at };
}

interface ScreenshotLightboxProps {
  /** Any agent of the thread. */
  agentId: AgentId;
  /** The screenshot to open at. */
  start: Pick<Screenshot, "callId" | "path">;
  onClose: () => void;
}

/**
 * Every screenshot of the thread in a lightbox, opened at `start`. Mount it only while open:
 * it follows the whole store so new screenshots join the sequence as agents take them.
 */
export function ScreenshotLightbox({ agentId, start, onClose }: ScreenshotLightboxProps) {
  const agents = useAgents((s) => s.agents);
  const shots = useMemo(() => threadScreenshots(threadAgents(agents, agentId)), [agents, agentId]);
  const images = useMemo(() => shots.map(screenshotImage), [shots]);
  const [index, setIndex] = useState(() =>
    Math.max(
      0,
      shots.findIndex((s) => s.callId === start.callId && s.path === start.path),
    ),
  );
  return <ImageLightbox images={images} index={index} onIndexChange={setIndex} onClose={onClose} />;
}
