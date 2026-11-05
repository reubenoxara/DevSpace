import { useId, useState } from "react";
import { useNavigate } from "react-router";
import { Plus } from "lucide-react";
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
import { Input } from "@/components/ui/input";
import type { AgentTemplate, Project } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { isSlug, slugify } from "./model";
import { useCreateAgent } from "./queries";

const TEMPLATES: { value: AgentTemplate; title: string; description: string }[] = [
  {
    value: "report",
    title: "Read-only report",
    description:
      "Reads a ticket and the code, changes nothing, and writes a report. Like Bug triage.",
  },
  {
    value: "repository",
    title: "Reviews the repository",
    description:
      "Reads the whole repository, with no ticket, changes nothing, and writes a report. For audits and reviews.",
  },
  {
    value: "ticket",
    title: "Works on a ticket",
    description: "Changes the code on a branch of its own and commits locally. Nothing is pushed.",
  },
  {
    value: "blank",
    title: "Blank",
    description: "No repository and no ticket: a skill and a report.",
  },
];

export function NewAgentButton({ project }: { project: Project }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <Plus strokeWidth={1.5} />
        New agent
      </Button>
      {open && <NewAgentDialog project={project} onClose={() => setOpen(false)} />}
    </>
  );
}

function NewAgentDialog({ project, onClose }: { project: Project; onClose: () => void }) {
  const navigate = useNavigate();
  const create = useCreateAgent(project.id);
  const nameId = useId();
  const idId = useId();
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [idEdited, setIdEdited] = useState(false);
  const [template, setTemplate] = useState<AgentTemplate>("report");
  const agentId = idEdited ? id : slugify(name);
  const taken = project.manifest?.tools.some((t) => t.id === agentId) ?? false;
  const idError = !agentId
    ? null
    : !isSlug(agentId)
      ? "Lowercase letters, digits and dashes."
      : taken
        ? "There's already an agent with this id."
        : null;
  const ready = name.trim() !== "" && agentId !== "" && !idError;

  const submit = () =>
    create.mutate(
      { agentId, name: name.trim(), template },
      {
        onSuccess: (files) => {
          onClose();
          void navigate(
            `/agents/${encodeURIComponent(project.id)}/${encodeURIComponent(files.id)}?tab=agent`,
          );
        },
      },
    );

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (ready) submit();
          }}
        >
          <DialogHeader>
            <DialogTitle>New agent</DialogTitle>
            <DialogDescription>
              A folder in {project.displayDir} with its settings and a skill to fill in. It runs
              with the same guardrails as every agent.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-5">
            <div className="flex flex-col gap-1.5">
              <label htmlFor={nameId} className="text-sm font-medium text-fg">
                Name
              </label>
              <Input
                id={nameId}
                autoFocus
                placeholder="Release notes"
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <label htmlFor={idId} className="text-sm font-medium text-fg">
                Id
              </label>
              <Input
                id={idId}
                value={agentId}
                placeholder="release-notes"
                onChange={(e) => {
                  setIdEdited(true);
                  setId(e.target.value);
                }}
                className={cn("font-mono", idError && "border-error/60")}
              />
              <p className={cn("text-xs", idError ? "text-error" : "text-fg-muted")}>
                {idError ?? "Its folder's name, and how runs and schedules name it."}
              </p>
            </div>
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1.5 text-sm font-medium text-fg">Start from</legend>
              {TEMPLATES.map((t) => (
                <label
                  key={t.value}
                  className={cn(
                    "flex cursor-pointer items-start gap-3 rounded-md border border-border px-3 py-2.5 transition-colors hover:bg-bg-hover",
                    template === t.value && "border-border-strong bg-bg-hover",
                  )}
                >
                  <input
                    type="radio"
                    name="template"
                    value={t.value}
                    checked={template === t.value}
                    onChange={() => setTemplate(t.value)}
                    className="mt-1 accent-accent"
                  />
                  <span className="flex flex-col gap-0.5">
                    <span className="text-sm font-medium text-fg">{t.title}</span>
                    <span className="text-xs text-fg-muted">{t.description}</span>
                  </span>
                </label>
              ))}
            </fieldset>
            {create.error && (
              <p role="alert" className="text-sm text-error">
                {create.error.message}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!ready || create.isPending}>
              Create agent
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
