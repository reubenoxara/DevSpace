import { useState } from "react";
import { useSearchParams } from "react-router";
import { FileCog, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip } from "@/components/ui/tooltip";
import type { ConfigEntry, ConfigFileInfo } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { DotenvEditor } from "./DotenvEditor";
import { JsonEditor } from "./JsonEditor";
import { NewClientDialog } from "./NewClientDialog";
import { useConfigFiles } from "./queries";

/**
 * The project's config files from the manifest's `configFiles`: a list on the
 * left, the chosen file's editor on the right. The file is kept in the URL.
 */
export function ConfigTab({ projectId }: { projectId: string }) {
  const [params, setParams] = useSearchParams();
  const config = useConfigFiles(projectId);
  const [newClientFor, setNewClientFor] = useState<number | null>(null);

  if (config.isPending) return <Skeleton className="h-64 w-full" />;
  if (config.error) {
    return <p className="text-sm text-error">Couldn't load config files: {config.error.message}</p>;
  }
  const { entries, files } = config.data;
  if (entries.length === 0) {
    return (
      <EmptyState
        icon={FileCog}
        title="No config files"
        description="List the files this tool reads in its manifest's configFiles to edit them here."
      />
    );
  }

  const selected =
    files.find((f) => f.id === params.get("file")) ?? files.find((f) => f.exists) ?? files[0];
  const select = (id: string) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        next.set("file", id);
        return next;
      },
      { replace: true },
    );

  return (
    <div className="grid grid-cols-[240px_1fr] items-start gap-6">
      <nav aria-label="Config files" className="flex flex-col gap-5">
        {entries.map((entry, i) => (
          <FileGroup
            key={entry.path}
            entry={entry}
            files={files.filter((f) => f.entry === i)}
            selectedId={selected?.id}
            onSelect={select}
            onNewClient={() => setNewClientFor(i)}
          />
        ))}
      </nav>

      <div className="min-w-0">
        {!selected ? (
          <EmptyState
            icon={FileCog}
            title="No files yet"
            description="None of the manifest's config files exist yet."
          />
        ) : selected.format === "dotenv" ? (
          <DotenvEditor key={selected.id} projectId={projectId} fileId={selected.id} />
        ) : (
          <JsonEditor key={selected.id} projectId={projectId} fileId={selected.id} />
        )}
      </div>

      {newClientFor !== null && (
        <NewClientDialog
          projectId={projectId}
          entry={newClientFor}
          pattern={entries[newClientFor].path}
          onOpenChange={(open) => !open && setNewClientFor(null)}
          onCreated={(file) => {
            setNewClientFor(null);
            select(file.id);
          }}
        />
      )}
    </div>
  );
}

function FileGroup({
  entry,
  files,
  selectedId,
  onSelect,
  onNewClient,
}: {
  entry: ConfigEntry;
  files: ConfigFileInfo[];
  selectedId?: string;
  onSelect: (id: string) => void;
  onNewClient: () => void;
}) {
  return (
    <section aria-label={entry.label ?? entry.path} className="flex flex-col gap-1">
      <div className="flex items-center justify-between gap-2 px-2">
        <h3 className="truncate text-xs font-medium text-fg-subtle">{entry.label ?? entry.path}</h3>
        {entry.canAddClient && (
          <Tooltip content="New client">
            <Button variant="ghost" size="icon-sm" aria-label="New client" onClick={onNewClient}>
              <Plus strokeWidth={1.5} />
            </Button>
          </Tooltip>
        )}
      </div>
      {files.length === 0 && (
        <p className="px-2 font-mono text-xs text-fg-subtle">No {entry.path} files</p>
      )}
      {files.map((file) => (
        <button
          key={file.id}
          type="button"
          onClick={() => onSelect(file.id)}
          aria-current={file.id === selectedId ? "true" : undefined}
          className={cn(
            "focus-ring flex h-8 items-center gap-2 rounded-sm px-2 text-left text-sm text-fg-muted transition-colors hover:bg-bg-hover hover:text-fg",
            file.id === selectedId && "bg-bg-hover text-fg",
          )}
        >
          <span className="min-w-0 flex-1 truncate font-mono text-xs">
            {file.client ?? file.id}
          </span>
          {!file.exists ? (
            <span className="text-xs text-fg-subtle">missing</span>
          ) : (
            file.openToOthers &&
            file.format === "dotenv" && (
              <span
                className="size-1.5 shrink-0 rounded-full bg-warning"
                aria-label="Readable by other users"
                title="Readable by other users"
              />
            )
          )}
        </button>
      ))}
    </section>
  );
}
