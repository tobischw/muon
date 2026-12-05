import { useRef, type ComponentProps } from "react";
import { fadeIn } from "@/lib/motion";

/**
 * A title that fades to its new text when it changes (a thread named or renamed), without
 * moving anything. The text it first renders with just shows.
 */
export function FadingTitle({ title, ...props }: { title: string } & Omit<ComponentProps<"span">, "children" | "ref">) {
  const initial = useRef(title);
  return (
    <span key={title} ref={title === initial.current ? undefined : fadeIn} {...props}>
      {title}
    </span>
  );
}
