import { useMemo, useState } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { CircleAlert, FileText, ListChecks } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { Segmented } from "@/components/ui/segmented";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Markdown } from "@/features/outputs/Markdown";
import { formatRelative } from "@/features/runs/format";
import { runKeys } from "@/features/runs/queries";
import {
  ipc,
  type PipelineRun,
  type PipelineStepView,
  type ToolPreview,
  type ToolPreviewItem,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";

type Step = PipelineRun["def"]["steps"][number];

/**
 * What to read before Continue on a step that publishes: the reports of the
 * steps before it, and the tool's preview of what it would publish, when its
 * manifest names one.
 */
export function BeforeContinue({
  run,
  step,
  info,
}: {
  run: PipelineRun;
  step: Step;
  info: PipelineStepView;
}) {
  const done = run.def.steps
    .map((s) => run.steps.find((x) => x.stepId === s.id))
    .filter((s) => s && s.stepId !== step.id && s.status === "succeeded" && s.runId)
    .map((s) => ({ stepId: s!.stepId, runId: s!.runId! }));
  const reports = useQueries({
    queries: done.map((s) => ({
      queryKey: [...runKeys.report(s.runId), true],
      queryFn: () => ipc.runReport(s.runId),
    })),
  });
  const preview = useQuery({
    queryKey: ["toolPreview", step.projectId, step.toolId, run.id],
    queryFn: () => ipc.readToolPreview(step.projectId, step.toolId),
    enabled: info.preview,
  });
  const withReports = done
    .map((s, i) => ({ ...s, report: reports[i]?.data }))
    .filter((s) => s.report);
  const [picked, setPicked] = useState<string | null>(null);

  if (withReports.length === 0 && !info.preview) return null;
  const previewLabel = preview.data?.label ?? "Preview";
  const tab = picked ?? (withReports[0] ? `report:${withReports[0].stepId}` : "preview");
  const count = preview.data?.items.filter((i) => !i.skipped).length;

  return (
    <section aria-label="Before you continue" className="flex flex-col">
      <h2 className="text-sm font-medium">Before you continue</h2>
      <p className="text-[13px] text-fg-muted">
        {info.toolName} publishes. Read what came before it, and what it would write.
      </p>
      <Tabs value={tab} onValueChange={setPicked}>
        <TabsList>
          {withReports.map((s) => (
            <TabsTrigger key={s.stepId} value={`report:${s.stepId}`}>
              {withReports.length > 1 ? (
                <>
                  Report <span className="font-mono text-xs text-fg-muted">{s.stepId}</span>
                </>
              ) : (
                "Report"
              )}
            </TabsTrigger>
          ))}
          {info.preview && (
            <TabsTrigger value="preview">
              {previewLabel}
              {count != null && (
                <>
                  {" "}
                  <span className="font-mono text-xs text-fg-muted">{count}</span>
                </>
              )}
            </TabsTrigger>
          )}
        </TabsList>
        {withReports.map((s) => (
          <TabsContent key={s.stepId} value={`report:${s.stepId}`}>
            <Markdown text={s.report!.text} />
            {s.report!.truncated && (
              <p className="mt-4 text-xs text-fg-muted">Only the first 2 MB is shown.</p>
            )}
          </TabsContent>
        ))}
        {info.preview && (
          <TabsContent value="preview">
            {preview.isPending ? (
              <Skeleton className="h-64 w-full" />
            ) : preview.error ? (
              <EmptyState
                icon={CircleAlert}
                title="Couldn't read the preview"
                description={preview.error.message}
              />
            ) : !preview.data ? (
              <EmptyState
                icon={ListChecks}
                title="No preview yet"
                description={`${info.toolName}'s preview is written by its dry run. Add a step before it that writes one.`}
              />
            ) : (
              <PreviewView
                preview={preview.data}
                stale={preview.data.modified * 1000 < Date.parse(run.createdAt)}
                image={(path) => ipc.readToolPreviewImage(step.projectId, step.toolId, path)}
              />
            )}
          </TabsContent>
        )}
      </Tabs>
    </section>
  );
}

const ALL = "__all";

function PreviewView({
  preview,
  stale,
  image,
}: {
  preview: ToolPreview;
  stale: boolean;
  image: (path: string) => ReturnType<typeof ipc.readToolPreviewImage>;
}) {
  const actions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const item of preview.items) {
      const a = actionOf(item);
      counts.set(a, (counts.get(a) ?? 0) + 1);
    }
    return [...counts];
  }, [preview.items]);
  const [filter, setFilter] = useState(ALL);
  const shown = preview.items.filter((i) => filter === ALL || actionOf(i) === filter);
  const [selectedIndex, setSelectedIndex] = useState<number>(0);
  const selected = shown[selectedIndex] ?? shown[0];
  const written = new Date(preview.modified * 1000).toISOString();

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        {preview.title && <h3 className="text-sm font-medium">{preview.title}</h3>}
        {preview.summary && <p className="text-[13px] text-fg-muted">{preview.summary}</p>}
        <p className="text-xs text-fg-subtle" title={written}>
          Written {formatRelative(written)}
        </p>
        {stale && (
          <p className="flex items-start gap-2 text-xs text-warning">
            <CircleAlert className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
            Written before this pipeline run started, so it may not be what will be published.
          </p>
        )}
      </div>
      {preview.also.length > 0 && (
        <details className="rounded-md border border-border bg-bg-subtle px-3 py-2 text-[13px]">
          <summary className="cursor-pointer text-fg-muted">
            Also, needing no review ({preview.also.length})
          </summary>
          <ul className="mt-2 flex flex-col gap-1 font-mono text-xs">
            {preview.also.map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ul>
        </details>
      )}
      {preview.items.length === 0 ? (
        <p className="text-sm text-fg-muted">Nothing to publish.</p>
      ) : (
        <>
          {actions.length > 1 && (
            <Segmented
              aria-label="Show"
              className="self-start"
              value={filter}
              onValueChange={(v) => {
                setFilter(v);
                setSelectedIndex(0);
              }}
              options={[
                { value: ALL, label: `All ${preview.items.length}` },
                ...actions.map(([a, n]) => ({ value: a, label: `${a} ${n}` })),
              ]}
            />
          )}
          <div className="grid grid-cols-[minmax(0,340px)_minmax(0,1fr)] gap-4">
            <ul
              aria-label={preview.label ?? "Preview"}
              className="max-h-[720px] divide-y divide-border overflow-y-auto rounded-md border border-border text-[13px]"
            >
              {shown.map((item, i) => (
                <li key={`${item.id}-${i}`}>
                  <button
                    type="button"
                    aria-pressed={item === selected}
                    onClick={() => setSelectedIndex(i)}
                    className={cn(
                      "focus-ring flex w-full flex-col gap-1 px-3 py-2 text-left transition-colors hover:bg-bg-hover",
                      item === selected && "bg-bg-hover",
                      item.skipped && "text-fg-muted",
                    )}
                  >
                    <span className="flex items-center gap-2">
                      <ActionBadge item={item} />
                      <span className="font-mono text-xs text-fg-muted">{item.key ?? "new"}</span>
                    </span>
                    <span className="truncate">{item.title}</span>
                  </button>
                </li>
              ))}
            </ul>
            {selected && <PreviewDetail key={`${selected.id}-${selected.title}`} item={selected} image={image} />}
          </div>
        </>
      )}
    </div>
  );
}

function PreviewDetail({
  item,
  image,
}: {
  item: ToolPreviewItem;
  image: (path: string) => ReturnType<typeof ipc.readToolPreviewImage>;
}) {
  const picture = useQuery({
    queryKey: ["toolPreviewImage", item.image],
    queryFn: () => image(item.image!),
    enabled: !!item.image,
    staleTime: Infinity,
  });
  return (
    <article
      aria-label={item.title}
      className="flex min-w-0 flex-col gap-4 rounded-md border border-border bg-bg-subtle p-4"
    >
      <header className="flex flex-col gap-2">
        <div className="flex items-center gap-2">
          <ActionBadge item={item} />
          <span className="font-mono text-[13px] text-fg-muted">{item.key ?? "new"}</span>
        </div>
        <h3 className="text-base font-semibold">{item.title}</h3>
        {item.tags.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {item.tags.map((t) => (
              <Badge key={t}>{t}</Badge>
            ))}
          </div>
        )}
      </header>
      {item.reason && (
        <p className="rounded-md border border-border bg-bg p-3 text-[13px] text-fg-muted">
          {item.reason}
        </p>
      )}
      {item.image &&
        (picture.data?.type === "image" ? (
          <img
            src={picture.data.dataUrl}
            alt={`Screenshot of ${item.title}`}
            className="max-h-[480px] self-start rounded-md border border-border bg-bg object-contain"
          />
        ) : picture.isPending ? (
          <Skeleton className="h-40 w-full" />
        ) : (
          <p className="text-xs text-fg-subtle">
            {picture.error ? `Couldn't show the image: ${picture.error.message}` : "The image is too big to show."}
          </p>
        ))}
      {item.body ? (
        <Markdown text={item.body} className="max-w-none" />
      ) : (
        !item.skipped && (
          <p className="flex items-center gap-2 text-[13px] text-fg-muted">
            <FileText className="size-4" strokeWidth={1.5} />
            Its text stays as it is.
          </p>
        )
      )}
      {item.comment && (
        <div className="flex flex-col gap-1 border-t border-border pt-4">
          <h4 className="text-xs font-medium text-fg-muted">Comment it adds</h4>
          <Markdown text={item.comment} className="max-w-none" />
        </div>
      )}
    </article>
  );
}

function actionOf(item: ToolPreviewItem): string {
  return item.action ?? (item.skipped ? "Left alone" : "Publish");
}

function ActionBadge({ item }: { item: ToolPreviewItem }) {
  const action = actionOf(item);
  const variant = item.skipped ? "default" : /^(create|new)/i.test(action) ? "success" : "accent";
  return <Badge variant={variant}>{action}</Badge>;
}
