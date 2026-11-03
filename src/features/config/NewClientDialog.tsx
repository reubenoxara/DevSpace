import { useState } from "react";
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
import { toast } from "@/components/ui/toast-store";
import type { ConfigFileInfo } from "@/lib/ipc";
import { useNewClient } from "./queries";

const VALID = /^[A-Za-z0-9][A-Za-z0-9_-]*$/;

/** Makes a client file for a pattern like `clients/*.env`, from its example with values blanked. */
export function NewClientDialog({
  projectId,
  entry,
  pattern,
  onOpenChange,
  onCreated,
}: {
  projectId: string;
  entry: number;
  pattern: string;
  onOpenChange: (open: boolean) => void;
  onCreated: (file: ConfigFileInfo) => void;
}) {
  const create = useNewClient(projectId);
  const [name, setName] = useState("");
  const invalid = name !== "" && (!VALID.test(name) || name.length > 64);

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!name || invalid) return;
            create.mutate(
              { entry, name },
              {
                onSuccess: (file) => {
                  toast(`Made ${file.id}`, {
                    description: "Fill in its values and save.",
                    variant: "success",
                  });
                  onCreated(file);
                },
                onError: (err) =>
                  toast("Couldn't add the client", { description: err.message, variant: "error" }),
              },
            );
          }}
        >
          <DialogHeader>
            <DialogTitle>New client</DialogTitle>
            <DialogDescription>
              Makes a file from the folder's example, or from another client's file with its values
              emptied. It's private to you.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2">
            <Label htmlFor="client-name">Name</Label>
            <Input
              id="client-name"
              autoFocus
              placeholder="FP_BAU"
              value={name}
              onChange={(e) => setName(e.target.value)}
              aria-invalid={invalid}
              className="font-mono aria-invalid:border-error/60"
            />
            {invalid ? (
              <p className="text-xs text-error">
                Use letters, digits, _ and -, starting with a letter or digit.
              </p>
            ) : (
              <p className="font-mono text-xs text-fg-subtle">
                {pattern.replace("*", name || "NAME")}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!name || invalid || create.isPending}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
