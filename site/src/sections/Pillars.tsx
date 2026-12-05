import { DitherCanvas } from "@site/components/DitherCanvas";
import { PILLARS } from "@brand/copy.ts";

/** Why threads: the model behind Muon, each piece with its own animated art. */
export function Pillars() {
  return (
    <section id="threads" className="mx-auto max-w-6xl scroll-mt-14 px-6 pt-32">
      <div className="max-w-2xl">
        <h2 className="text-4xl font-semibold tracking-[-0.03em] text-balance">One chat can't hold a whole project.</h2>
        <p className="mt-5 text-lg leading-relaxed text-muted-foreground text-pretty">
          Most AI tools give you one long conversation. Muon gives each piece of work its own thread, and each thread its own agents, branch and
          history.
        </p>
      </div>
      <div className="mt-16 grid gap-x-12 gap-y-16 sm:grid-cols-2 lg:grid-cols-3">
        {Object.values(PILLARS).map((pillar) => (
          <article key={pillar.title}>
            <DitherCanvas scene={pillar.scene} width={64} scale={2} className="-ml-3" />
            <h3 className="mt-5 text-lg font-semibold tracking-tight">{pillar.title}</h3>
            <p className="mt-2 leading-relaxed text-muted-foreground text-pretty">{pillar.body}</p>
          </article>
        ))}
      </div>
    </section>
  );
}
