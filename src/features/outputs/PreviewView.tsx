/**
 * A publishing tool's preview (`outputs::preview`): what it would publish,
 * item by item, with each item's text, image and comment. Shown before
 * Continue on a pipeline run's page, and on the run page of a tool that names
 * the preview file.
 */
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, FileText } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Segmented } from "@/components/ui/segmented";
import { Skeleton } from "@/components/ui/skeleton";
import { Markdown } from "@/features/outputs/Markdown";
import { formatRelative } from "@/features/runs/format";
import { type ipc, type ToolPreview, type ToolPreviewItem } from "@/lib/ipc";
import { cn } from "@/lib/utils";

const ALL = "__all";

export function PreviewView({
  preview,
  warning,
  image,
}: {
  preview: ToolPreview;
  /** Why it may not be what was, or will be, published. */
  warning?: string;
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
        {warning && (
          <p className="flex items-start gap-2 text-xs text-warning">
            <CircleAlert className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
            {warning}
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
            {selected && (
              <PreviewDetail
                key={`${selected.id}-${selected.title}`}
                item={selected}
                image={image}
              />
            )}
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
            {picture.error
              ? `Couldn't show the image: ${picture.error.message}`
              : "The image is too big to show."}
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
