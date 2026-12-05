import { useNow } from "@/hooks/use-now";
import { formatRelative } from "@/lib/format";

/** "5m ago", kept current. Its own component so only this text re-renders as time passes. */
export function RelativeTime({ at, className }: { at: number; className?: string }) {
  const now = useNow(true);
  return (
    <time dateTime={new Date(at).toISOString()} title={new Date(at).toLocaleString()} className={className}>
      {formatRelative(at, now)}
    </time>
  );
}
