import { Star } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import { filledStars, ratingPrivacyNote, STAR_COUNT, starLabel, starsForKey } from "./rating";

interface StarRatingProps {
  /** The saved stars; null when not rated. */
  value: number | null;
  /** Where the rating goes, for the tooltip. */
  sourceName: string;
  disabled?: boolean;
  onRate: (stars: number) => void;
}

const STARS = Array.from({ length: STAR_COUNT }, (_, i) => i + 1);

/** "Your rating": five outline stars; hovering previews, clicking saves. Arrow keys move, Enter or Space rates. */
export function StarRating({ value, sourceName, disabled = false, onRate }: StarRatingProps) {
  const [hovered, setHovered] = useState<number | null>(null);
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const filled = filledStars(hovered, value);

  const onKeyDown = (event: KeyboardEvent) => {
    const next = starsForKey(event.key, hovered ?? value);
    if (next === null) return;
    event.preventDefault();
    buttons.current[next - 1]?.focus();
  };

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div role="radiogroup" aria-label="Your rating" className="flex items-center" onMouseLeave={() => setHovered(null)} onKeyDown={onKeyDown}>
          {STARS.map((stars) => (
            <button
              key={stars}
              ref={(button) => {
                buttons.current[stars - 1] = button;
              }}
              type="button"
              role="radio"
              aria-checked={value === stars}
              aria-label={starLabel(stars)}
              tabIndex={stars === (value ?? 1) ? 0 : -1}
              disabled={disabled}
              onMouseEnter={() => setHovered(stars)}
              onFocus={() => setHovered(stars)}
              onBlur={() => setHovered(null)}
              onClick={() => onRate(stars)}
              className="rounded-sm p-0.5 text-muted-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:opacity-60"
            >
              <Star className={cn("size-4", stars <= filled && "fill-current text-foreground")} strokeWidth={1.5} />
            </button>
          ))}
        </div>
      </TooltipTrigger>
      <TooltipContent>{ratingPrivacyNote(sourceName)}</TooltipContent>
    </Tooltip>
  );
}
