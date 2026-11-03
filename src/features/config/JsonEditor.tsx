import { useState } from "react";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { IpcError, type JsonView } from "@/lib/ipc";
import { CodeEditor } from "./CodeEditor";
import { ConflictBanner } from "./ConflictBanner";
import { FileHeader } from "./FileHeader";
import { useJsonConfig, useSaveJson } from "./queries";

export function JsonEditor({ projectId, fileId }: { projectId: string; fileId: string }) {
  const query = useJsonConfig(projectId, fileId);

  if (query.isPending) return <Skeleton className="h-64 w-full" />;
  if (query.error) {
    return <p className="text-sm text-error">Couldn't read this file: {query.error.message}</p>;
  }
  return (
    <JsonForm
      key={query.data.version}
      projectId={projectId}
      view={query.data}
      onReload={() => void query.refetch()}
    />
  );
}

function JsonForm({
  projectId,
  view,
  onReload,
}: {
  projectId: string;
  view: JsonView;
  onReload: () => void;
}) {
  const save = useSaveJson(projectId, view.file.id);
  const [text, setText] = useState(view.text ?? "");
  const [conflict, setConflict] = useState(false);
  // The editor keeps its own text; remount it to discard.
  const [editorKey, setEditorKey] = useState(0);

  if (view.text === null) {
    return (
      <div className="flex flex-col gap-4">
        <FileHeader projectId={projectId} file={view.file} />
        <EmptyState
          icon={Lock}
          title="This file holds secrets"
          description={
            <>
              It has {view.secretKeys.map((k) => `"${k}"`).join(", ")}, so DevSpace doesn't show or
              edit it. Change it in your editor.
            </>
          }
        />
      </div>
    );
  }

  let parseError: string | null = null;
  try {
    JSON.parse(text);
  } catch (e) {
    parseError = e instanceof Error ? e.message : "Not valid JSON";
  }
  const changed = text !== view.text;

  return (
    <div className="flex flex-col gap-4">
      <FileHeader projectId={projectId} file={view.file} />
      {conflict && <ConflictBanner name={view.file.name} onReload={onReload} />}
      <CodeEditor
        key={editorKey}
        value={view.text}
        onChange={setText}
        label={view.file.name}
        className="min-h-64"
      />
      <div className="flex h-12 items-center justify-between gap-4 border-t border-border pt-3">
        <span className={parseError ? "text-xs text-error" : "text-xs text-fg-subtle"}>
          {parseError ?? (changed ? "Unsaved changes" : "It's checked as JSON before it's saved.")}
        </span>
        <div className="flex items-center gap-2">
          {changed && (
            <Button
              variant="ghost"
              onClick={() => {
                setText(view.text ?? "");
                setEditorKey((k) => k + 1);
              }}
            >
              Discard
            </Button>
          )}
          <Button
            variant="primary"
            disabled={!changed || !!parseError || save.isPending || conflict}
            onClick={() =>
              save.mutate(
                { version: view.version, text },
                {
                  onSuccess: () => toast(`Saved ${view.file.name}`, { variant: "success" }),
                  onError: (err) => {
                    if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
                    else toast("Couldn't save", { description: err.message, variant: "error" });
                  },
                },
              )
            }
          >
            Save
          </Button>
        </div>
      </div>
    </div>
  );
}
