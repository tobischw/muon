import { Button } from "@/components/ui/button";
import { DitherArt, HEADLINE, orbScene, PILLARS, SUMMARY, type Pillar } from "@/features/brand";
import { useEnterKey } from "./use-enter-key";

/** How Muon works, in the landing page's words. Limits and models come up in their own setup steps. */
const HIGHLIGHTS: Pillar[] = [PILLARS.threads, PILLARS.subagents, PILLARS.branches, PILLARS.checkpoints];

/** The first thing a new user sees: what Muon is, how it works, and the way in. */
export function WelcomeStep({ onNext }: { onNext: () => void }) {
  useEnterKey(onNext);

  return (
    <div className="flex flex-col gap-14">
      <header className="flex animate-fade-up items-center gap-12">
        <div className="flex flex-1 flex-col gap-5">
          <h1 className="text-5xl font-semibold tracking-[-0.035em] text-balance">{HEADLINE}</h1>
          <p className="max-w-xl text-lg leading-relaxed text-muted-foreground text-pretty">{SUMMARY}</p>
        </div>
        <DitherArt scene={orbScene} scale={3} label="Muon" className="max-md:hidden" />
      </header>
      <ul className="grid grid-cols-2 gap-10 md:grid-cols-4">
        {HIGHLIGHTS.map((pillar, i) => (
          <Highlight key={pillar.title} pillar={pillar} delayMs={120 + i * 60} />
        ))}
      </ul>
      {/* Not autofocused: in a short window that would scroll the headline away. Enter continues anyway. */}
      <footer className="flex justify-end">
        <Button size="lg" onClick={onNext} className="min-w-40 animate-fade-up">
          Get started
        </Button>
      </footer>
    </div>
  );
}

/** A pillar framed as on the landing page: its art, unboxed, over a title and one sentence. */
function Highlight({ pillar: { scene, title, brief }, delayMs }: { pillar: Pillar; delayMs: number }) {
  return (
    <li className="flex animate-fade-up flex-col [animation-fill-mode:backwards]" style={{ animationDelay: `${delayMs}ms` }}>
      {/* The art has empty margin; pulling it left lines its ink up with the text. */}
      <DitherArt scene={scene} className="-ml-3" />
      <h2 className="mt-4 font-semibold tracking-tight">{title}</h2>
      <p className="mt-1.5 leading-relaxed text-muted-foreground text-pretty">{brief}</p>
    </li>
  );
}
