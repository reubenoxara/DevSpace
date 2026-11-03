import { ExternalLink, FolderOpen } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Segmented } from "@/components/ui/segmented";
import { Skeleton } from "@/components/ui/skeleton";
import { formatBytes, formatDateTime, formatRelative } from "@/features/runs/format";
import type { OutputFile } from "@/lib/ipc";
import { Markdown } from "./Markdown";
import { iso, show, type OutputItem } from "./util";
import { useOutputContent } from "./queries";

/** JSON pretty-printed when it parses; JSON Lines one value per line. */
function prettyJson(text: string): string {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    const lines = text.split("\n").filter((l) => l.trim());
    try {
      return lines.map((l) => JSON.stringify(JSON.parse(l))).join("\n");
    } catch {
      return text;
    }
  }
}

export function OutputViewer({
  projectId,
  item,
  file,
  label,
  onSelect,
}: {
  projectId: string;
  item: OutputItem;
  file: OutputFile;
  label?: string;
  onSelect: (id: string) => void;
}) {
  const content = useOutputContent(projectId, file.id);
  const versions = [item.latest, ...item.rounds];

  return (
    <article aria-label={file.name} className="flex flex-col gap-4">
      <header className="flex flex-col gap-3 border-b border-border pb-4">
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-1">
            <h3 className="truncate font-mono text-sm font-medium text-fg" title={file.id}>
              {file.name}
            </h3>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-muted">
              {label && <Badge>{label}</Badge>}
              {file.ticket && <Badge className="font-mono">{file.ticket}</Badge>}
              <span title={formatDateTime(iso(file.modified))}>
                {formatRelative(iso(file.modified))}
              </span>
              <span className="font-mono">{formatBytes(file.size)}</span>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => show(projectId, "file", file.id, "finder")}
            >
              <FolderOpen strokeWidth={1.5} />
              Show in Finder
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => show(projectId, "file", file.id, "defaultApp")}
            >
              <ExternalLink strokeWidth={1.5} />
              Open
            </Button>
          </div>
        </div>
        {versions.length > 1 && (
          <Segmented
            aria-label="Round"
            value={file.id}
            onValueChange={onSelect}
            options={versions.map((v) => ({
              value: v.id,
              label: v === item.latest ? "Latest" : `Round ${v.round}`,
            }))}
            className="self-start"
          />
        )}
      </header>

      {content.isPending ? (
        <Skeleton className="h-64 w-full" />
      ) : content.error ? (
        <p className="text-sm text-error">Couldn't read it: {content.error.message}</p>
      ) : content.data.type === "text" ? (
        <>
          {file.kind === "markdown" ? (
            <Markdown text={content.data.text} />
          ) : (
            <pre className="overflow-x-auto rounded-md border border-border bg-bg p-3 font-mono text-[12px] leading-5 whitespace-pre-wrap text-fg select-text">
              {file.kind === "json" ? prettyJson(content.data.text) : content.data.text}
            </pre>
          )}
          {content.data.truncated && (
            <p className="text-xs text-fg-subtle">
              Only the first 2 MB is shown. Open it to see the rest.
            </p>
          )}
        </>
      ) : content.data.type === "image" ? (
        <img
          src={content.data.dataUrl}
          alt={file.name}
          className="max-w-full rounded-md border border-border"
        />
      ) : (
        <EmptyState
          icon={ExternalLink}
          title="Opens in another app"
          description={`DevSpace doesn't show ${file.kind === "pdf" ? "PDFs" : "this kind of file"}.`}
          action={
            <Button onClick={() => show(projectId, "file", file.id, "defaultApp")}>Open</Button>
          }
        />
      )}
    </article>
  );
}
