import { toast } from "@/components/ui/toast-store";
import { ipc, type OutputFile, type OutputTarget, type ShowIn } from "@/lib/ipc";

/** One output and its earlier rounds (`x.round1.md`), newest round first. */
export type OutputItem = { latest: OutputFile; rounds: OutputFile[] };

export const iso = (seconds: number) => new Date(seconds * 1000).toISOString();

/** Groups files by ticket, newest group first; files without a ticket go last. */
export function groupOutputs(
  files: OutputFile[],
): { ticket: string | null; items: OutputItem[] }[] {
  const items = new Map<string, OutputFile[]>();
  for (const f of files) {
    const dir = f.id.slice(0, f.id.length - f.name.length);
    const key = `${f.entry}:${dir}${f.base}`;
    items.set(key, [...(items.get(key) ?? []), f]);
  }
  const groups = new Map<string | null, OutputItem[]>();
  for (const versions of items.values()) {
    // The file without a round is the latest; otherwise the highest round is.
    const sorted = [...versions].sort((a, b) => (b.round ?? Infinity) - (a.round ?? Infinity));
    const item = { latest: sorted[0], rounds: sorted.slice(1) };
    const ticket = item.latest.ticket;
    groups.set(ticket, [...(groups.get(ticket) ?? []), item]);
  }
  const newest = (list: OutputItem[]) => Math.max(...list.map((i) => i.latest.modified));
  return [...groups]
    .map(([ticket, list]) => ({
      ticket,
      items: list.sort((a, b) => b.latest.modified - a.latest.modified),
    }))
    .sort((a, b) =>
      a.ticket === null ? 1 : b.ticket === null ? -1 : newest(b.items) - newest(a.items),
    );
}

/** Shows an output in Finder or opens it, with a toast if that fails. */
export function show(projectId: string, target: OutputTarget, id: string, showIn: ShowIn) {
  void ipc
    .showOutput(projectId, target, id, showIn)
    .catch((err: Error) =>
      toast("Couldn't open it", { description: err.message, variant: "error" }),
    );
}
