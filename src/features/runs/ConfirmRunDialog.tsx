import { TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

/** The warning a tool's `confirm` asks the user to accept before every run. */
export function ConfirmRunDialog({
  open,
  toolName,
  warning,
  command,
  pending,
  onConfirm,
  onOpenChange,
}: {
  open: boolean;
  toolName: string;
  warning: string;
  command?: string;
  pending?: boolean;
  onConfirm: () => void;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Run {toolName}?</DialogTitle>
          <DialogDescription>This tool asks you to check before every run.</DialogDescription>
        </DialogHeader>
        <DialogBody className="flex flex-col gap-3">
          <div className="flex gap-3 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2.5 text-sm">
            <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" strokeWidth={1.5} />
            <span className="text-fg">{warning}</span>
          </div>
          {command && (
            <code className="block rounded-sm border border-border bg-bg px-3 py-2 font-mono text-xs break-all text-fg-muted">
              $ {command}
            </code>
          )}
        </DialogBody>
        <DialogFooter>
          <DialogClose asChild>
            <Button>Cancel</Button>
          </DialogClose>
          <Button variant="destructive" onClick={onConfirm} disabled={pending}>
            Run anyway
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
