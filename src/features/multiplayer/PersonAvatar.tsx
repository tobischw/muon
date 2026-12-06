import { useState } from "react";
import { agentColor } from "@/features/agents/status";
import { cn } from "@/lib/utils";
import { NOT_LOADED, avatarFace, pictureLoaded, type PictureLoad } from "./avatar";
import { initials } from "./people";

interface PersonAvatarProps {
  name: string;
  /** Index into the person palette, as the host gives it; none for someone not let in yet. */
  color?: number;
  /** Their picture's address (`pictureUrl`); the initials show while it loads, and without one. */
  picture?: string | null;
  size?: "sm" | "md" | "lg";
  title?: string;
  className?: string;
}

/**
 * A person: their picture in a circle, or their initials in their color (ux §1). With a picture,
 * their color stays as a thin ring inside the circle.
 */
export function PersonAvatar({ name, color, picture, size = "sm", title, className }: PersonAvatarProps) {
  const [load, setLoad] = useState<PictureLoad>(NOT_LOADED);
  const face = avatarFace(picture, load);
  const tint = color === undefined ? undefined : agentColor(color);
  return (
    <span
      role="img"
      aria-label={title ?? name}
      title={title ?? name}
      style={face === "initials" && tint ? { backgroundColor: tint } : undefined}
      className={cn(
        "relative inline-flex shrink-0 items-center justify-center overflow-hidden rounded-full font-medium select-none",
        // The page's own background color reads on every person color, light or dark.
        tint === undefined ? "bg-foreground text-background" : "text-background",
        { sm: "size-4 text-[9px]", md: "size-6 text-[11px]", lg: "size-10 text-sm" }[size],
        className,
      )}
    >
      {face === "initials" && initials(name)}
      {picture && (
        <img
          key={picture}
          src={picture}
          alt=""
          draggable={false}
          onLoad={() => setLoad(pictureLoaded(picture))}
          onError={() => setLoad(NOT_LOADED)}
          className={cn("absolute inset-0 size-full object-cover", face === "picture" ? "opacity-100" : "opacity-0")}
        />
      )}
      {face === "picture" && tint && (
        <span aria-hidden className="absolute inset-0 rounded-full" style={{ boxShadow: `inset 0 0 0 1px ${tint}` }} />
      )}
    </span>
  );
}

/** The small mark before a person's name: their picture, else a dot in their color. */
export function PersonDot({ color, picture }: { color: number; picture?: string | null }) {
  const [load, setLoad] = useState<PictureLoad>(NOT_LOADED);
  if (picture && avatarFace(picture, load) === "picture") {
    return <img src={picture} alt="" draggable={false} className="size-3.5 shrink-0 rounded-full object-cover" />;
  }
  return (
    <>
      <span aria-hidden style={{ backgroundColor: agentColor(color) }} className="size-1.5 shrink-0 rounded-full" />
      {picture && <img src={picture} alt="" hidden onLoad={() => setLoad(pictureLoaded(picture))} onError={() => setLoad(NOT_LOADED)} />}
    </>
  );
}
