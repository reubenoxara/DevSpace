import { ShieldAlert } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast-store";
import type { ConfigFileInfo } from "@/lib/ipc";
import { formatMode } from "./format";
import { useMakePrivate } from "./queries";

/** The file's name, path and permissions, with a warning when others can read a dotenv file. */
export function FileHeader({ projectId, file }: { projectId: string; file: ConfigFileInfo }) {
  const makePrivate = useMakePrivate(projectId);

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-baseline justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 className="truncate font-mono text-sm font-medium text-fg">{file.name}</h3>
          <span className="truncate font-mono text-xs text-fg-subtle select-text">
            {file.displayPath}
          </span>
        </div>
        {file.mode !== null && (
          <Badge className="font-mono" title="Permissions">
            {formatMode(file.mode)}
          </Badge>
        )}
      </div>
      {file.format === "dotenv" && file.openToOthers && file.mode !== null && (
        <div
          role="alert"
          className="flex items-center gap-3 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-sm text-warning"
        >
          <ShieldAlert className="size-4 shrink-0" strokeWidth={1.5} />
          <span className="flex-1">
            Other users on this Mac can read this file (mode {formatMode(file.mode)}). Files with
            tokens should be private to you.
          </span>
          <Button
            size="sm"
            disabled={makePrivate.isPending}
            onClick={() =>
              makePrivate.mutate(file.id, {
                onSuccess: () => toast(`${file.name} is now private (600)`, { variant: "success" }),
                onError: (err) =>
                  toast("Couldn't change its permissions", {
                    description: err.message,
                    variant: "error",
                  }),
              })
            }
          >
            Make private
          </Button>
        </div>
      )}
    </div>
  );
}
