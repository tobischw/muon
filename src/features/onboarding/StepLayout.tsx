import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { DitherArt, type Scene } from "@/features/brand";
import { useEnterKey } from "./use-enter-key";

interface StepAction {
  label: string;
  onClick: () => void;
  disabled?: boolean;
}

interface StepLayoutProps {
  /** The step's illustration, above its title. */
  art: Scene;
  title: string;
  hint: string;
  primary: StepAction;
  onBack?: () => void;
  /** Quiet alternative next to the primary action, like "Later". */
  secondary?: StepAction;
  children?: ReactNode;
}

/** Art, title, content and Back / Continue for one onboarding step. Enter runs the primary action. */
export function StepLayout({ art, title, hint, primary, onBack, secondary, children }: StepLayoutProps) {
  useEnterKey(() => {
    if (!primary.disabled) primary.onClick();
  });

  return (
    <div className="flex flex-col gap-8 animate-fade-up">
      {/* Framed like the landing page's pillars: unboxed art, its ink lined up with the title. */}
      <header className="flex flex-col">
        <DitherArt scene={art} className="-ml-3" />
        <h1 className="mt-5 text-3xl font-semibold tracking-[-0.03em] text-balance">{title}</h1>
        <p className="mt-2 text-lg leading-relaxed text-muted-foreground text-pretty">{hint}</p>
      </header>
      {children}
      <footer className="flex items-center gap-2">
        {onBack && (
          <Button variant="ghost" onClick={onBack} className="-ml-3 text-muted-foreground">
            Back
          </Button>
        )}
        <span className="flex-1" />
        {secondary && (
          <Button variant="link" onClick={secondary.onClick} disabled={secondary.disabled} className="text-muted-foreground">
            {secondary.label}
          </Button>
        )}
        <Button size="lg" onClick={primary.onClick} disabled={primary.disabled}>
          {primary.label}
        </Button>
      </footer>
    </div>
  );
}
