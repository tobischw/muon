import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useCommandDialogs } from "./commands";

/** Asks before a shell command marked `confirm` runs, showing the exact command line. */
export function CommandConfirmDialog() {
  const confirm = useCommandDialogs((s) => s.confirm);
  if (!confirm) return null;
  return (
    <Dialog open onOpenChange={(open) => !open && confirm.answer(false)}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Run {confirm.title}?</DialogTitle>
          <DialogDescription>It runs this on your computer:</DialogDescription>
        </DialogHeader>
        <pre className="selectable overflow-x-auto rounded-md border px-3 py-2 font-mono text-xs">{confirm.command}</pre>
        <DialogFooter>
          <Button variant="ghost" onClick={() => confirm.answer(false)}>
            Cancel
          </Button>
          <Button onClick={() => confirm.answer(true)} autoFocus>
            Run
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** A finished command's output, read-only. */
export function CommandOutputDialog() {
  const output = useCommandDialogs((s) => s.output);
  if (!output) return null;
  const { exitCode, timedOut } = output.result;
  return (
    <Dialog open onOpenChange={(open) => !open && useCommandDialogs.setState({ output: null })}>
      <DialogContent className="flex max-h-[80vh] flex-col sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{output.title}</DialogTitle>
          <DialogDescription>{timedOut ? "Timed out" : exitCode === null ? "Stopped" : `Exit code ${exitCode}`}</DialogDescription>
        </DialogHeader>
        <pre className="selectable min-h-0 overflow-auto rounded-md border px-3 py-2 font-mono text-xs whitespace-pre-wrap">
          {output.result.output || "No output"}
        </pre>
      </DialogContent>
    </Dialog>
  );
}
