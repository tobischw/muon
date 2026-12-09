import { TriangleAlert } from "lucide-react";
import type { ProblemReport } from "@/lib/protocol";
import { problemLine } from "./problems";

/** A problem the agent reported, in its transcript: one line, and what it saw below. */
export function ProblemRow({ report }: { report: ProblemReport }) {
  return (
    <div className="flex items-start gap-2.5 text-sm">
      <TriangleAlert className="mt-0.5 size-4 shrink-0 text-status-waiting" />
      <div className="min-w-0">
        <p className="selectable">{problemLine(report)}</p>
        {report.details && <p className="selectable mt-0.5 whitespace-pre-wrap text-muted-foreground">{report.details}</p>}
      </div>
    </div>
  );
}
