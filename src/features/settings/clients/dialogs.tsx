import { useId, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Label } from "@/components/ui/input";
import { clientNameProblem } from "./names";

/** Asks for a name (new or renamed), checked as the store checks it. */
export function NameDialog({
  title,
  description,
  initial = "",
  placeholder,
  submitLabel,
  pending,
  note,
  onSubmit,
  onOpenChange,
}: {
  title: string;
  description: ReactNode;
  initial?: string;
  placeholder?: string;
  submitLabel: string;
  pending: boolean;
  /** Shown under the field when the name is fine. */
  note?: ReactNode;
  onSubmit: (name: string) => void;
  onOpenChange: (open: boolean) => void;
}) {
  const id = useId();
  const [name, setName] = useState(initial);
  const trimmed = name.trim();
  const problem = clientNameProblem(trimmed);
  const disabled = !trimmed || !!problem || trimmed === initial || pending;
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!disabled) onSubmit(trimmed);
          }}
        >
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription>{description}</DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2">
            <Label htmlFor={id}>{initial ? "New name" : "Name"}</Label>
            <Input
              id={id}
              autoFocus
              placeholder={placeholder}
              value={name}
              onChange={(e) => setName(e.target.value)}
              aria-invalid={!!problem}
              className="font-mono aria-invalid:border-error/60"
            />
            {problem ? (
              <p className="text-xs text-error">{problem}</p>
            ) : (
              <p className="text-xs text-fg-subtle">{note ?? "Names are unique ignoring case."}</p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={disabled}>
              {submitLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Confirms something that can't be undone from DevSpace, such as moving a file to the Trash. */
export function ConfirmDialog({
  title,
  description,
  confirmLabel,
  pending,
  onConfirm,
  onOpenChange,
}: {
  title: string;
  description: ReactNode;
  confirmLabel: string;
  pending: boolean;
  onConfirm: () => void;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button type="button" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={pending} onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
