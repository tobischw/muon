import { ArrowUp, ChevronDown, Paperclip } from "lucide-react";
import type { ReactNode } from "react";

/**
 * A thread's composer while its agent works (src/features/chat/Composer.tsx): the steer
 * placeholder, model, effort and permission pickers, the send-mode toggle and send.
 */
export function Composer() {
  return (
    <div className="px-4 pt-2 pb-4">
      <div className="mx-auto max-w-3xl rounded-2xl border bg-background shadow-xs">
        <div className="min-h-12 px-4 pt-3 text-base text-muted-foreground">Steer — it reads this at its next step</div>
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
            <div className="hidden h-7 items-center rounded-lg bg-muted p-0.5 text-xs whitespace-nowrap @lg/center:flex">
              <span className="flex h-6 items-center gap-1.5 rounded-md bg-background px-2 shadow-xs">
                At next step
                <span className="font-mono text-[10px] opacity-60">↵</span>
              </span>
              <span className="flex h-6 items-center gap-1.5 px-2 text-muted-foreground">
                After this turn
                <span className="font-mono text-[10px] opacity-60">⌥↵</span>
              </span>
            </div>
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
