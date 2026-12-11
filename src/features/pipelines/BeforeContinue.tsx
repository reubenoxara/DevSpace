import { useState } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { CircleAlert, ListChecks } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Markdown } from "@/features/outputs/Markdown";
import { PreviewView } from "@/features/outputs/PreviewView";
import { runKeys } from "@/features/runs/queries";
import { ipc, type PipelineRun, type PipelineStepView } from "@/lib/ipc";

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
                warning={
                  preview.data.modified * 1000 < Date.parse(run.createdAt)
                    ? "Written before this pipeline run started, so it may not be what will be published."
                    : undefined
                }
                image={(path) => ipc.readToolPreviewImage(step.projectId, step.toolId, path)}
              />
            )}
          </TabsContent>
        )}
      </Tabs>
    </section>
  );
}
