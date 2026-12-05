import type { ReactNode } from "react";
import { fadeUp } from "@/lib/motion";
import "../context-build.css";

/** The quiet bordered card the build states share, at the top of the overview. Each state eases in. */
export function BuildCardFrame({ children }: { children: ReactNode }) {
  return (
    <section aria-label="Project context build" className="shrink-0 border-b px-3 py-3">
      <div ref={fadeUp} className="flex flex-col gap-2.5 rounded-lg border bg-card px-3 py-2.5">
        {children}
      </div>
    </section>
  );
}
