import { TriangleAlert } from "lucide-react";
import { cn } from "@/lib/utils";
import { problemsLine } from "./problems";

/** A small amber mark on a thread or a schedule run whose agents reported problems. */
export function ProblemMark({ count, className }: { count: number; className?: string }) {
  if (count === 0) return null;
  const line = problemsLine(count);
  return (
    <span title={line} className={cn("shrink-0 text-status-waiting", className)}>
      <TriangleAlert aria-label={line} className="size-3" />
    </span>
  );
}
