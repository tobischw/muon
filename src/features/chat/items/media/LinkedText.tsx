import { NO_FILES, splitFileRefs } from "./file-refs";
import { FileLink } from "./FileLink";
import { useFileIndex, useWorktreeAgent } from "./worktree";

interface LinkedTextProps {
  text: string;
  /**
   * For step rows: links show no underline until hovered, and the file name stands out from its
   * dimmed directory, so a column of paths reads as a list of file names.
   */
  quiet?: boolean;
}

/** Plain text with paths to worktree files and artifacts turned into links. */
export function LinkedText({ text, quiet }: LinkedTextProps) {
  const files = useFileIndex(useWorktreeAgent()) ?? NO_FILES;
  return splitFileRefs(text, files).map(({ text, ref }, i) =>
    ref ? (
      <FileLink key={i} fileRef={ref} className={quiet ? "no-underline hover:underline" : undefined}>
        {quiet ? <QuietPath path={text} /> : text}
      </FileLink>
    ) : (
      text
    ),
  );
}

function QuietPath({ path }: { path: string }) {
  const slash = path.lastIndexOf("/") + 1;
  return (
    <>
      <span className="opacity-60">{path.slice(0, slash)}</span>
      <span className="text-foreground/90">{path.slice(slash)}</span>
    </>
  );
}
