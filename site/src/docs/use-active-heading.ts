import { useEffect, useState } from "react";

/** How far below the top of the window a heading counts as reached: under the sticky header. */
const OFFSET = 96;

/** The id of the last heading scrolled past, for highlighting it in "On this page". */
export function useActiveHeading(ids: string[]): string | undefined {
  const [active, setActive] = useState<string>();
  const key = ids.join(" ");
  useEffect(() => {
    const list = key ? key.split(" ") : [];
    const update = () => {
      let current: string | undefined = list[0];
      for (const id of list) {
        const element = document.getElementById(id);
        if (element && element.getBoundingClientRect().top <= OFFSET) current = id;
      }
      // At the very bottom, the last heading may never reach the top: count it as read.
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 2) current = list.at(-1);
      setActive(current);
    };
    update();
    window.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    return () => {
      window.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [key]);
  return active;
}
