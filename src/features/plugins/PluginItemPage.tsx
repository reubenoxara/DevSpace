import { Link, useParams, useSearchParams } from "react-router";
import { FileCode2, FileText, Puzzle } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { Markdown } from "@/features/outputs/Markdown";
import type { ItemFile, PluginItemView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ItemRoles, ItemWarnings } from "./PluginLibrary";
import { pluginPath } from "@/features/agent-editor/model";
import { splitFrontMatter } from "./pluginItem";
import { usePluginItem } from "@/features/agent-editor/queries";

const KINDS: Record<string, string> = {
  skills: "Skill",
  agents: "Sub-agent",
  commands: "Command",
};

export function PluginItemCrumb() {
  const { item = "" } = useParams();
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {item}
    </span>
  );
}

/** `/plugins/<project>/<name>/<kind>/<item>`: how a skill, sub-agent or command works. */
export function PluginItemPage() {
  const { projectId = "", name = "", kind = "", item = "" } = useParams();
  const query = usePluginItem(projectId, name, `${kind}/${item}`);

  if (query.isPending) {
    return (
      <Page title={item}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (query.error) {
    return (
      <Page title={item}>
        <EmptyState
          icon={Puzzle}
          title="Couldn't read it"
          description={
            <>
              {query.error.message} <Link to={pluginPath(projectId, name)}>Back to {name}</Link>
            </>
          }
        />
      </Page>
    );
  }
  return <ItemBody projectId={projectId} view={query.data} />;
}

/** A path relative to `from`'s folder, without `..` past the top; null if it leaves. */
function resolve(from: string, href: string): string | null {
  const clean = href.split(/[?#]/)[0]!;
  if (!clean || clean.startsWith("/")) return null;
  const parts = from.split("/").slice(0, -1);
  for (const p of clean.split("/")) {
    if (p === "" || p === ".") continue;
    if (p === "..") {
      if (!parts.length) return null;
      parts.pop();
    } else parts.push(decodeURIComponent(p));
  }
  return parts.join("/");
}

function ItemBody({ projectId, view }: { projectId: string; view: PluginItemView }) {
  const [params, setParams] = useSearchParams();
  const files = view.files;
  const shown = files.find((f) => f.path === params.get("file")) ?? files[0];
  const open = (path: string) =>
    setParams(
      (p) => {
        const next = new URLSearchParams(p);
        if (path === files[0]?.path) next.delete("file");
        else next.set("file", path);
        return next;
      },
      { replace: true },
    );
  const { item } = view;

  return (
    <Page title={item.name} description={item.description ?? undefined}>
      <div className="flex flex-col gap-6">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-fg-muted">
          <Badge>{KINDS[view.kind] ?? view.kind}</Badge>
          <span>
            In <Link to={pluginPath(projectId, view.plugin)}>{view.plugin}</Link>
          </span>
          <span>
            {view.usedBy.length === 0 ? (
              "No agent loads it"
            ) : (
              <>
                Loaded by{" "}
                {view.usedBy.map((a, i) => (
                  <span key={a}>
                    {i > 0 && ", "}
                    <Link to={`/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(a)}`}>
                      {a}
                    </Link>
                  </span>
                ))}
              </>
            )}
          </span>
        </div>
        {item.warnings.length > 0 && <ItemWarnings warnings={item.warnings} />}
        {item.roles.length > 0 && <ItemRoles roles={item.roles} />}

        <div className={cn("grid gap-6", files.length > 1 && "grid-cols-[13rem_minmax(0,1fr)]")}>
          {files.length > 1 && (
            <nav aria-label="Files" className="flex flex-col gap-0.5">
              <span className="mb-1 text-xs font-medium text-fg-subtle">Files</span>
              {files.map((f) => {
                const Icon = f.path.endsWith(".md") ? FileText : FileCode2;
                return (
                  <button
                    key={f.path}
                    type="button"
                    aria-current={f === shown ? "page" : undefined}
                    onClick={() => open(f.path)}
                    className={cn(
                      "focus-ring flex h-7 items-center gap-2 rounded-sm px-2 text-left font-mono text-xs transition-colors hover:bg-bg-hover",
                      f === shown ? "bg-bg-hover text-fg" : "text-fg-muted",
                    )}
                  >
                    <Icon className="size-3.5 shrink-0" strokeWidth={1.5} />
                    <span className="truncate">{f.path}</span>
                  </button>
                );
              })}
            </nav>
          )}
          {shown && (
            <FileView
              file={shown}
              onLink={(href) => {
                const to = resolve(shown.path, href);
                if (to && files.some((f) => f.path === to)) {
                  open(to);
                  return true;
                }
                return false;
              }}
            />
          )}
        </div>

        {view.scripts.length > 0 && (
          <section aria-label="Scripts" className="flex flex-col gap-2">
            <h2 className="text-sm font-medium text-fg">Scripts</h2>
            <p className="text-sm text-fg-muted">
              DevSpace never runs these. An agent that ticks one in its Plugins runs it inside its
              own sandbox.
            </p>
            <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
              {view.scripts.map((s) => (
                <li key={s.id} className="flex items-center gap-3 px-4 py-2 text-[13px]">
                  <button
                    type="button"
                    className="focus-ring rounded-sm font-mono text-fg hover:underline"
                    onClick={() => open(s.file)}
                  >
                    {s.file}
                  </button>
                  <Badge>{s.interpreter}</Badge>
                  {s.test && <Badge>Test</Badge>}
                  <span className="ml-auto text-xs text-fg-muted">
                    {s.tickedBy.length ? `Ticked by ${s.tickedBy.join(", ")}` : "Not ticked"}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </Page>
  );
}

function FileView({ file, onLink }: { file: ItemFile; onLink: (href: string) => boolean }) {
  const markdown = file.path.endsWith(".md");
  const { fields, body } =
    markdown && file.text ? splitFrontMatter(file.text) : { fields: [], body: "" };
  return (
    <article
      aria-label={file.path}
      className="flex min-w-0 flex-col gap-3 rounded-md border border-border bg-bg-subtle p-5"
    >
      <header className="flex items-center justify-between gap-4">
        <span className="font-mono text-xs text-fg-muted">{file.path}</span>
        <span className="font-mono text-xs text-fg-subtle">{formatSize(file.size)}</span>
      </header>
      {file.text === null ? (
        <p className="text-sm text-fg-muted">
          {file.size > 0 ? "Not shown: it isn't text, or the page is already long." : "Empty."}
        </p>
      ) : markdown ? (
        <>
          {fields.length > 0 && (
            <dl className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1 rounded-md border border-border bg-bg px-3 py-2 text-xs">
              {fields.map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="font-mono text-fg-subtle">{k}</dt>
                  <dd className="text-fg-muted">{v}</dd>
                </div>
              ))}
            </dl>
          )}
          <Markdown text={body} onLocalLink={onLink} />
        </>
      ) : (
        <pre className="overflow-x-auto font-mono text-[12px] leading-5 text-fg select-text">
          {file.text}
        </pre>
      )}
      {file.truncated && (
        <p className="text-xs text-fg-subtle">Cut short: only the first 256 KB is shown.</p>
      )}
    </article>
  );
}

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
