import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { PanZoom } from "./PanZoom";

/** A rendered diagram at large size, to pan and zoom around. */
export function DiagramDialog({ svg, onClose }: { svg: string; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent aria-describedby={undefined} className="gap-3 p-4 sm:max-w-[min(90vw,1200px)]">
        <DialogTitle className="text-sm font-normal text-foreground/90">Diagram</DialogTitle>
        <PanZoom svg={svg} className="h-[75vh] rounded-md border" />
      </DialogContent>
    </Dialog>
  );
}
