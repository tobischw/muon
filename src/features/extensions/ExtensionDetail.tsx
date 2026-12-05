import { BadgeCheck, RotateCw } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { RelativeTime } from "@/features/artifacts/RelativeTime";
import { Markdown } from "@/features/chat/items/Markdown";
import { api } from "@/lib/api";
import type { ExtensionSummary, MarketplaceDetail } from "@/lib/protocol";
import { reloadDev } from "./actions";
import { CapabilityList } from "./CapabilityList";
import { ContributionsList } from "./ContributionsList";
import { DetailActions } from "./DetailActions";
import { ExtensionIcon } from "./ExtensionIcon";
import { formatBytes, formatCount, publisherOf, sourceDescription, versionNote } from "./model";
import { failedRuntime, setupLine } from "./runtime-setup";
import { useExtensions } from "./store";
import { useExtensionDetail } from "./use-extension-detail";
import type { ExtensionSelection } from "./view";

/** The right column: one extension's header and actions, problems, and its tabs. */
export function ExtensionDetail({ selection }: { selection: ExtensionSelection }) {
  const { installed, detail, market, loading, error } = useExtensionDetail(selection);
  const sources = useExtensions((s) => s.sources);
  const recommended = useExtensions((s) => s.list?.recommended.includes(selection.id) ?? false);

  const summary = installed ?? market;
  if (!summary) {
    return <DetailNote>{loading ? null : (error ?? "This extension isn’t installed or listed in any source.")}</DetailNote>;
  }

  const publisher = market?.publisher.displayName ?? publisherOf(selection.id);
  const version = installed?.version ?? market?.latest ?? "";
  const source = selection.source ?? market?.source ?? null;
  const capabilities = detail?.capabilities ?? market?.capabilities ?? [];
  const readme = detail?.readme ?? market?.readme ?? null;
  const changelog = detail?.changelog ?? market?.changelog ?? null;
  const origin = installed ? sourceDescription(installed.source, sources) : (sources.find((s) => s.id === market?.source)?.name ?? market?.source);

  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-5 px-8 py-8">
      <header className="flex items-start gap-4">
        <ExtensionIcon icon={summary.icon} className="size-10" />
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h1 className="text-2xl font-semibold tracking-tight">{summary.displayName}</h1>
          <p className="selectable flex flex-wrap items-center gap-x-1.5 text-sm text-muted-foreground">
            <span>{selection.id}</span>·<span className="tabular-nums">{version}</span>·
            <span className="flex items-center gap-1">
              {publisher}
              {market?.publisher.verified && <BadgeCheck aria-label="Verified publisher" className="size-3.5" />}
            </span>
            {origin && <>·<span>{origin}</span></>}
            {market && <>·<span title="Downloads">{formatCount(market.downloads)} downloads</span></>}
          </p>
          <p className="text-[15px]">{summary.description}</p>
          {recommended && <p className="text-sm text-muted-foreground">Recommended for this project</p>}
        </div>
        <DetailActions id={selection.id} installed={installed} market={market} source={source} publisher={publisher} />
      </header>
      {installed && <Problems extension={installed} />}
      {installed?.source.kind === "dev" && <DevInfo extension={installed} path={installed.source.path} />}
      <Tabs defaultValue="overview" className="gap-4">
        <TabsList variant="line" className="-ml-2">
          <TabsTrigger value="overview">Overview</TabsTrigger>
          {detail && <TabsTrigger value="contributions">Contributions</TabsTrigger>}
          <TabsTrigger value="capabilities">What it can do</TabsTrigger>
          {(market || changelog) && <TabsTrigger value="versions">Versions</TabsTrigger>}
        </TabsList>
        <TabsContent value="overview">{readme ? <Markdown text={readme} /> : <p className="text-sm text-muted-foreground">No README.</p>}</TabsContent>
        {detail && (
          <TabsContent value="contributions">
            <ContributionsList extensionId={detail.id} contributions={detail.contributions} />
          </TabsContent>
        )}
        <TabsContent value="capabilities">
          <CapabilityList capabilities={capabilities} newIds={installed?.update?.newPermissions} />
        </TabsContent>
        <TabsContent value="versions" className="flex flex-col gap-6">
          {market && <Versions market={market} installed={installed?.version ?? null} />}
          {changelog && <Markdown text={changelog} />}
        </TabsContent>
      </Tabs>
    </div>
  );
}

/** Load and runtime problems, inline, newest last, with Retry when a runtime couldn't be set up. */
function Problems({ extension }: { extension: ExtensionSummary }) {
  const setup = useExtensions((s) => s.runtimeSetups[extension.id]);
  const lines = [...extension.problems, ...extension.runtimeProblems.map((p) => `${p.contribution}: ${p.message}`)];
  if (extension.status === "incompatible") lines.unshift("Not compatible with this version of Muon.");
  const runtime = failedRuntime(extension.runtimeProblems);
  if (lines.length === 0 && !setup) return null;
  return (
    <div className="flex flex-col gap-2 border-y py-3">
      <ul aria-label="Problems" className="flex flex-col gap-1">
        {lines.map((line, index) => (
          <li key={index} className="selectable flex gap-2 text-sm break-words">
            <span aria-hidden className="w-3 shrink-0 text-center font-semibold">!</span>
            {line}
          </li>
        ))}
      </ul>
      {setup ? (
        <p className="text-sm text-muted-foreground">{setupLine(setup)}</p>
      ) : (
        runtime && (
          <Button variant="outline" size="xs" className="self-start" onClick={() => void retrySetup(runtime, extension.id)}>
            <RotateCw />
            Retry
          </Button>
        )
      )}
    </div>
  );
}

async function retrySetup(runtime: string, extensionId: string): Promise<void> {
  try {
    await api.setupRuntime(runtime, extensionId);
  } catch {
    // The failure is recorded as a problem and shown above.
  }
}

function DevInfo({ extension, path }: { extension: ExtensionSummary; path: string }) {
  return (
    <div className="flex items-center gap-3 text-sm text-muted-foreground">
      <code className="selectable min-w-0 truncate font-mono text-xs" title={path}>
        {path}
      </code>
      {extension.reloadedAt !== null && (
        <span className="shrink-0">
          Reloaded <RelativeTime at={extension.reloadedAt} />
        </span>
      )}
      <Button variant="ghost" size="xs" onClick={() => void reloadDev(extension.id)}>
        <RotateCw />
        Reload
      </Button>
    </div>
  );
}

function Versions({ market, installed }: { market: MarketplaceDetail; installed: string | null }) {
  return (
    <table className="w-full text-sm">
      <tbody>
        {market.versions.map((v) => (
          <tr key={v.version} className="border-b last:border-0">
            <td className="py-1.5 pr-4 font-medium tabular-nums">{v.version}</td>
            <td className="py-1.5 pr-4 text-muted-foreground">{new Date(v.publishedAt).toLocaleDateString()}</td>
            <td className="py-1.5 pr-4 text-muted-foreground tabular-nums">{formatBytes(v.size)}</td>
            <td className="py-1.5 text-right text-muted-foreground">{versionNote(v, installed)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function DetailNote({ children }: { children: ReactNode }) {
  return <div className="grid h-full place-items-center p-8 text-sm text-muted-foreground">{children}</div>;
}
