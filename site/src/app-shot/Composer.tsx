import { ArrowUp, ChevronDown, Paperclip, StepForward } from "lucide-react";
import type { ReactNode } from "react";

/**
 * A thread's composer while its agent works (src/features/chat/Composer.tsx): the steer
 * placeholder, model, effort and permission pickers, the send mode and send.
 */
export function Composer() {
  return (
    <div className="pt-2 pb-4">
      <div className="rounded-2xl border bg-background shadow-xs">
        <div className="min-h-12 px-4 pt-3 text-base text-muted-foreground">Sent at its next step</div>
        <div className="flex items-center gap-1 px-2 pb-2">
          <span className="grid size-8 place-items-center text-muted-foreground">
            <Paperclip className="size-4" />
          </span>
          <Picker>
            <span className="font-medium text-foreground">Claude Opus 5.5</span>
          </Picker>
          <span className="hidden @2xl/center:contents">
            <Picker>High</Picker>
            <Picker>Auto-edit</Picker>
          </span>
          <div className="ml-auto flex items-center gap-1">
            <span className="hidden @lg/center:contents">
              <Picker>
                <StepForward className="size-3.5 shrink-0 @2xl/center:hidden" />
                <span className="hidden @2xl/center:inline">Next step</span>
              </Picker>
            </span>
            {/* Disabled, as with an empty draft. */}
            <span className="grid size-8 place-items-center rounded-lg bg-primary text-primary-foreground opacity-50">
              <ArrowUp className="size-4" />
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}

function Picker({ children }: { children: ReactNode }) {
  return (
    <span className="flex h-8 min-w-0 items-center gap-1 rounded-md px-2 text-sm whitespace-nowrap text-muted-foreground">
      {children}
      <ChevronDown className="size-3.5 shrink-0" />
    </span>
  );
}
