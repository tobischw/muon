import { PanelRightOpen } from "lucide-react";
import { useRef, type ReactNode, type RefObject } from "react";
import { useElementSize } from "@/hooks/use-element-size";
import type { AgentState } from "@/store/agents";
import { Sideline } from "./Sideline";
import { useSideline } from "./store";
import "./sideline.css";

/** Below this width the transcript needs the room more than the rail. */
const MIN_WIDTH = 520;

interface SidelineFrameProps {
  agent: AgentState;
  /** The transcript's scroll container, rendered as `children`. */
  scrollRef: RefObject<HTMLElement | null>;
  children: ReactNode;
}

/**
 * Lays the sideline rail over the transcript's right gutter, unless it's hidden or the panel is
 * too narrow. Over, not beside: the transcript keeps the panel's full width, so its column centers
 * on the same line as the task dock and composer below it.
 */
export function SidelineFrame({ agent, scrollRef, children }: SidelineFrameProps) {
  const frameRef = useRef<HTMLDivElement>(null);
  const fits = useElementSize(frameRef).width >= MIN_WIDTH;
  const shown = useSideline((s) => s.shown);
  const setShown = useSideline((s) => s.setShown);

  const rail = fits && shown;

  return (
    // `data-rail` hides the transcript's native scrollbar (sideline.css); it returns with the rail hidden.
    <div ref={frameRef} data-rail={rail || undefined} className="sideline-frame relative flex min-h-0 flex-1">
      {children}
      {fits &&
        (shown ? (
          <Sideline key={agent.info.id} agent={agent} scrollRef={scrollRef} onHide={() => setShown(false)} />
        ) : (
          <button
            type="button"
            onClick={() => setShown(true)}
            title="Show timeline"
            aria-label="Show timeline"
            className="absolute top-1.5 right-2.5 z-10 flex size-6 items-center justify-center rounded-md text-muted-foreground/60 hover:bg-accent hover:text-foreground"
          >
            <PanelRightOpen className="size-3.5" />
          </button>
        ))}
    </div>
  );
}
