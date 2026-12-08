import { Ellipsis } from "lucide-react";
import { useMemo } from "react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import type { CommandContribution } from "@/lib/protocol";
import { iconSource } from "../icons";
import { useExtensions } from "../store";
import { composerButtons } from "./composer";
import { runCommand } from "./commands";
import { useActiveWhenContext } from "./use-when-context";
import { whenHolds } from "./when";

const BUTTON_CLASS = "grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground";

/** Icon buttons for contributed composer actions: two per extension, the rest under "…". */
export function ExtensionComposerActions() {
  const contributions = useExtensions((s) => s.contributions);
  const context = useActiveWhenContext();
  const { shown, overflow } = useMemo(
    () =>
      composerButtons(
        contributions?.composerActions ?? [],
        (contributions?.commands ?? []).filter((c) => whenHolds(c.when, context)),
      ),
    [contributions, context],
  );
  if (shown.length === 0 && overflow.length === 0) return null;
  return (
    <>
      {shown.map(({ command, icon }) => (
        <ActionButton key={command.id} command={command} icon={icon} />
      ))}
      {overflow.length > 0 && (
        <DropdownMenu modal={false}>
          <DropdownMenuTrigger aria-label="More actions" className={BUTTON_CLASS}>
            <Ellipsis className="size-4" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="min-w-48">
            {overflow.map(({ command }) => (
              <DropdownMenuItem key={command.id} onSelect={() => void runCommand(command)}>
                {command.title}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </>
  );
}

function ActionButton({ command, icon }: { command: CommandContribution; icon: string | null }) {
  const source = iconSource(icon ?? command.icon);
  return (
    <button type="button" aria-label={command.title} title={command.title} onClick={() => void runCommand(command)} className={BUTTON_CLASS}>
      {source.kind === "lucide" ? <source.icon className="size-4" /> : <img src={source.url} alt="" className="size-4 grayscale" />}
    </button>
  );
}
