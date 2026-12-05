import { iconSource } from "@/features/extensions/icons";
import { cn } from "@/lib/utils";

interface ParticipantAvatarProps {
  name: string;
  /** `lucide:<name>`, a `data:` URL, or null for the name's initial. */
  icon: string | null;
  className?: string;
}

/**
 * Someone else in a thread, as a small round avatar. A picture keeps its colors, like a person's
 * photo in a chat app; icons and initials stay monochrome.
 */
export function ParticipantAvatar({ name, icon, className }: ParticipantAvatarProps) {
  const base = cn("grid size-6 shrink-0 place-items-center overflow-hidden rounded-full border bg-muted", className);
  if (!icon) {
    return (
      <span aria-hidden className={cn(base, "text-[11px] font-semibold text-muted-foreground")}>
        {name.trim().charAt(0).toUpperCase()}
      </span>
    );
  }
  const source = iconSource(icon);
  if (source.kind === "image") {
    return <img src={source.url} alt="" draggable={false} className={cn(base, "object-cover")} />;
  }
  const Icon = source.icon;
  return (
    <span aria-hidden className={base}>
      <Icon className="size-3.5 text-muted-foreground" />
    </span>
  );
}
