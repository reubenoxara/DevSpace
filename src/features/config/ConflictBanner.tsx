import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";

/** The file changed on disk since it was opened, so the save was refused. */
export function ConflictBanner({ name, onReload }: { name: string; onReload: () => void }) {
  return (
    <div
      role="alert"
      className="flex items-center gap-3 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
    >
      <span className="flex-1">
        {name} changed on disk since you opened it, so nothing was saved. Reload it to see the
        changes; your edits here will be lost.
      </span>
      <Button size="sm" onClick={onReload}>
        <RefreshCw strokeWidth={1.5} />
        Reload
      </Button>
    </div>
  );
}
