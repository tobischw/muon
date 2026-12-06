import { agentColor } from "@/features/agents/status";
import { cn } from "@/lib/utils";
import { initials } from "./people";

interface PersonAvatarProps {
  name: string;
  /** Index into the person palette, as the host gives it; none for someone not let in yet. */
  color?: number;
  size?: "sm" | "md";
  title?: string;
  className?: string;
}

/** A person's initials in their color: the one place multiplayer adds color (ux §1). */
export function PersonAvatar({ name, color, size = "sm", title, className }: PersonAvatarProps) {
  return (
    <span
      role="img"
      aria-label={title ?? name}
      title={title ?? name}
      style={color === undefined ? undefined : { backgroundColor: agentColor(color) }}
      className={cn(
        "inline-flex shrink-0 items-center justify-center rounded-full font-medium select-none",
        // The page's own background color reads on every person color, light or dark.
        color === undefined ? "bg-foreground text-background" : "text-background",
        size === "sm" ? "size-4 text-[9px]" : "size-6 text-[11px]",
        className,
      )}
    >
      {initials(name)}
    </span>
  );
}

/** The small dot before a person's name, in their color. */
export function PersonDot({ color }: { color: number }) {
  return <span aria-hidden style={{ backgroundColor: agentColor(color) }} className="size-1.5 shrink-0 rounded-full" />;
}
