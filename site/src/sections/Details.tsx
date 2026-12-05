import { DETAILS } from "@site/content";

/** Everything else, in brief. */
export function Details() {
  return (
    <section id="details" className="mx-auto max-w-6xl scroll-mt-14 px-6 pt-32">
      <h2 className="text-4xl font-semibold tracking-[-0.03em]">And the rest of the workday.</h2>
      <div className="mt-12 grid gap-px overflow-hidden rounded-xl border bg-border sm:grid-cols-2 lg:grid-cols-4">
        {DETAILS.map(({ icon: Icon, title, body }) => (
          <div key={title} className="bg-background p-6">
            <Icon className="size-5 text-muted-foreground" strokeWidth={1.75} aria-hidden />
            <h3 className="mt-4 font-semibold tracking-tight">{title}</h3>
            <p className="mt-1.5 text-[15px] leading-relaxed text-muted-foreground">{body}</p>
          </div>
        ))}
      </div>
    </section>
  );
}
