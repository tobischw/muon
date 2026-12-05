import { useMemo, useState } from "react";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { useLoad } from "@/hooks/use-load";
import { useNow } from "@/hooks/use-now";
import { useAgents } from "@/store/agents-store";
import { formatRelative } from "@/features/artifacts/format";
import { artifactLabel } from "@/features/artifacts/kind";
import { lastArtifactTouch, threadAgents } from "@/features/artifacts/touches";
import { ImageLightbox } from "@/features/chat/items/media/ImageLightbox";
import { LazyImage } from "@/features/chat/items/media/LazyImage";
import { latestScreenshots, recentThreadIds, type ProjectScreenshot } from "./recent-screenshots";

/** Only the most recently active threads are asked for their artifacts. */
const THREADS = 4;
const SHOWN = 6;

/** The project's latest screenshots across its recent threads. Hidden until there are some. */
export function ProjectScreenshots({ projectId }: { projectId: ProjectId }) {
  // A string, so the store only re-renders this when a thread or its artifacts change.
  const key = useAgents((s) =>
    recentThreadIds(s.agents, projectId, THREADS)
      .map((id) => `${id}@${lastArtifactTouch(threadAgents(s.agents, id))}`)
      .join(" "),
  );
  const load = useLoad(key || null, () => {
    const ids = key.split(" ").map((entry) => entry.slice(0, entry.lastIndexOf("@")));
    const lists = ids.map((agentId) =>
      api.listArtifacts(agentId).then(
        (files) => ({ agentId, files }),
        () => ({ agentId, files: [] }),
      ),
    );
    return Promise.all(lists).then((threads) => latestScreenshots(threads, SHOWN));
  });
  const [openAt, setOpenAt] = useState<number | null>(null);
  const now = useNow(true);

  if (load.status !== "ready" || load.data.length === 0) return null;
  const shots = load.data;

  return (
    <section aria-label="Screenshots" className="shrink-0 border-b px-4 py-3">
      <h2 className="pb-2 text-xs text-muted-foreground">Screenshots</h2>
      <ul className="grid grid-cols-3 gap-2">
        {shots.map((shot, i) => (
          <li key={`${shot.agentId}\0${shot.file.path}`}>
            <ScreenshotTile shot={shot} now={now} onOpen={() => setOpenAt(i)} />
          </li>
        ))}
      </ul>
      {openAt !== null && <ShotsLightbox shots={shots} index={openAt} onIndexChange={setOpenAt} onClose={() => setOpenAt(null)} />}
    </section>
  );
}

function ScreenshotTile({ shot, now, onOpen }: { shot: ProjectScreenshot; now: number; onOpen: () => void }) {
  const thread = useAgents((s) => s.agents[shot.agentId]?.info.title ?? "");
  const name = artifactLabel(shot.file.path).split("/").pop() ?? shot.file.path;
  return (
    <button
      type="button"
      onClick={onOpen}
      title={`${thread} · ${name}`}
      className="group relative block aspect-[16/10] w-full overflow-hidden rounded-md border border-dashed outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <LazyImage agentId={shot.agentId} path={shot.file.path} alt={name} version={shot.file.modifiedAt} className="size-full" />
      <span className="pointer-events-none absolute inset-x-0 bottom-0 flex gap-2 bg-background/85 px-2 py-0.5 text-[11px] text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
        <span className="min-w-0 flex-1 truncate text-left">{thread}</span>
        <span className="shrink-0 tabular-nums">{formatRelative(shot.file.modifiedAt, now)}</span>
      </span>
    </button>
  );
}

interface ShotsLightboxProps {
  shots: readonly ProjectScreenshot[];
  index: number;
  onIndexChange: (index: number) => void;
  onClose: () => void;
}

/** The overview's screenshots in a lightbox, captioned with their threads. */
function ShotsLightbox({ shots, ...props }: ShotsLightboxProps) {
  const agents = useAgents((s) => s.agents);
  const images = useMemo(
    () =>
      shots.map(({ agentId, file }) => ({
        agentId,
        path: file.path,
        caption: artifactLabel(file.path),
        detail: agents[agentId]?.info.title,
        at: file.modifiedAt,
        version: file.modifiedAt,
      })),
    [shots, agents],
  );
  return <ImageLightbox images={images} {...props} />;
}
