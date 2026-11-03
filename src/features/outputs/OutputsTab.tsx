import { useState } from "react";
import { useSearchParams } from "react-router";
import { FileText, FolderGit2 } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Segmented } from "@/components/ui/segmented";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { formatBytes, formatDateTime, formatRelative } from "@/features/runs/format";
import type { OutputEntry, Worktree } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { OutputViewer } from "./OutputViewer";
import { useOutputs, useWorktrees } from "./queries";
import { groupOutputs, iso, type OutputItem } from "./util";
import { WorktreeViewer } from "./WorktreeViewer";

const ALL = "all";

/** What the project's agents and scripts produced, and its agents' worktrees. */
export function OutputsTab({
  projectId,
  hasWorktrees,
}: {
  projectId: string;
  hasWorktrees: boolean;
}) {
  const [params, setParams] = useSearchParams();
  const view = hasWorktrees && params.get("view") === "worktrees" ? "worktrees" : "files";
  const set = (changes: Record<string, string | null>) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        for (const [k, v] of Object.entries(changes)) {
          if (v) next.set(k, v);
          else next.delete(k);
        }
        return next;
      },
      { replace: true },
    );

  return (
    <div className="flex flex-col gap-4">
      {hasWorktrees && (
        <Segmented
          aria-label="Show"
          value={view}
          onValueChange={(v) => set({ view: v === "files" ? null : v })}
          options={[
            { value: "files", label: "Files" },
            { value: "worktrees", label: "Worktrees" },
          ]}
          className="self-start"
        />
      )}
      {view === "files" ? (
        <Files
          projectId={projectId}
          selected={params.get("output")}
          onSelect={(id) => set({ output: id })}
        />
      ) : (
        <Worktrees
          projectId={projectId}
          selected={params.get("worktree")}
          onSelect={(id) => set({ worktree: id })}
        />
      )}
    </div>
  );
}

function Files({
  projectId,
  selected,
  onSelect,
}: {
  projectId: string;
  selected: string | null;
  onSelect: (id: string) => void;
}) {
  const outputs = useOutputs(projectId);
  const [entry, setEntry] = useState(ALL);
  const [search, setSearch] = useState("");

  if (outputs.isPending) return <Skeleton className="h-64 w-full" />;
  if (outputs.error) {
    return <p className="text-sm text-error">Couldn't list outputs: {outputs.error.message}</p>;
  }
  const { entries, files } = outputs.data;
  if (files.length === 0) {
    return (
      <EmptyState
        icon={FileText}
        title="Nothing here yet"
        description={`Files matching ${entries.map((e) => e.glob).join(", ")} show up here after a run.`}
      />
    );
  }

  const q = search.trim().toLowerCase();
  const shown = files.filter(
    (f) => (entry === ALL || String(f.entry) === entry) && (!q || f.id.toLowerCase().includes(q)),
  );
  const groups = groupOutputs(shown);
  const all = groupOutputs(files).flatMap((g) => g.items);
  const current =
    all.find((i) => i.latest.id === selected || i.rounds.some((r) => r.id === selected)) ??
    groups[0]?.items[0];
  const shownFile =
    [current?.latest, ...(current?.rounds ?? [])].find((f) => f?.id === selected) ??
    current?.latest;

  return (
    <div className="grid grid-cols-[300px_1fr] items-start gap-6">
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-2">
          <Input
            type="search"
            aria-label="Search outputs"
            placeholder="Search names, e.g. DE-3215"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            className="h-8"
          />
          {entries.length > 1 && (
            <Select value={entry} onValueChange={setEntry}>
              <SelectTrigger aria-label="Kind of output">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>All outputs</SelectItem>
                {entries.map((e, i) => (
                  <SelectItem key={e.glob} value={String(i)}>
                    {e.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </div>
        <nav
          aria-label="Outputs"
          className="flex max-h-[calc(100vh-280px)] flex-col gap-4 overflow-y-auto pr-1"
        >
          {groups.length === 0 && <p className="px-2 text-sm text-fg-subtle">Nothing matches.</p>}
          {groups.map((g) => (
            <section
              key={g.ticket ?? "none"}
              aria-label={g.ticket ?? "No ticket"}
              className="flex flex-col gap-0.5"
            >
              <h3 className="px-2 pb-1 font-mono text-xs font-medium text-fg-subtle">
                {g.ticket ?? "No ticket"}
              </h3>
              {g.items.map((item) => (
                <OutputRow
                  key={item.latest.id}
                  item={item}
                  entry={entries[item.latest.entry]}
                  active={item === current}
                  onSelect={() => onSelect(item.latest.id)}
                />
              ))}
            </section>
          ))}
        </nav>
        {entries.some((e) => e.truncated) && (
          <p className="px-2 text-xs text-fg-subtle">
            Only the first 2,000 files of each kind are listed.
          </p>
        )}
      </div>
      <div className="min-w-0">
        {current && shownFile && (
          <OutputViewer
            key={shownFile.id}
            projectId={projectId}
            item={current}
            file={shownFile}
            label={entries[shownFile.entry]?.label}
            onSelect={onSelect}
          />
        )}
      </div>
    </div>
  );
}

function OutputRow({
  item,
  entry,
  active,
  onSelect,
}: {
  item: OutputItem;
  entry?: OutputEntry;
  active: boolean;
  onSelect: () => void;
}) {
  const f = item.latest;
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={active ? "true" : undefined}
      title={f.id}
      className={cn(
        "focus-ring flex flex-col gap-0.5 rounded-sm px-2 py-1.5 text-left transition-colors hover:bg-bg-hover",
        active && "bg-bg-hover",
      )}
    >
      <span className="truncate font-mono text-xs text-fg">{f.name}</span>
      <span className="flex items-center gap-1.5 text-xs text-fg-subtle">
        {entry?.label}
        <span aria-hidden>·</span>
        <span title={formatDateTime(iso(f.modified))}>{formatRelative(iso(f.modified))}</span>
        {item.rounds.length > 0 && (
          <>
            <span aria-hidden>·</span>
            {item.rounds.length + 1} rounds
          </>
        )}
        <span aria-hidden>·</span>
        {formatBytes(f.size)}
      </span>
    </button>
  );
}

function Worktrees({
  projectId,
  selected,
  onSelect,
}: {
  projectId: string;
  selected: string | null;
  onSelect: (id: string) => void;
}) {
  const trees = useWorktrees(projectId, true);

  if (trees.isPending) return <Skeleton className="h-64 w-full" />;
  if (trees.error) {
    return <p className="text-sm text-error">Couldn't read worktrees: {trees.error.message}</p>;
  }
  if (trees.data.length === 0) {
    return (
      <EmptyState
        icon={FolderGit2}
        title="No worktrees"
        description="The agent's worktrees show up here, with their commits and changes."
      />
    );
  }
  const current = trees.data.find((t) => t.id === selected) ?? trees.data[0];

  return (
    <div className="grid grid-cols-[300px_1fr] items-start gap-6">
      <nav
        aria-label="Worktrees"
        className="flex max-h-[calc(100vh-240px)] flex-col gap-0.5 overflow-y-auto pr-1"
      >
        {trees.data.map((t) => (
          <WorktreeRow key={t.id} tree={t} active={t === current} onSelect={() => onSelect(t.id)} />
        ))}
      </nav>
      <div className="min-w-0">
        <WorktreeViewer key={current.id} projectId={projectId} tree={current} />
      </div>
    </div>
  );
}

function WorktreeRow({
  tree: t,
  active,
  onSelect,
}: {
  tree: Worktree;
  active: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={active ? "true" : undefined}
      title={t.id}
      className={cn(
        "focus-ring flex flex-col gap-0.5 rounded-sm px-2 py-1.5 text-left transition-colors hover:bg-bg-hover",
        active && "bg-bg-hover",
      )}
    >
      <span className="truncate font-mono text-xs text-fg">{t.name}</span>
      <span className="flex items-center gap-1.5 truncate text-xs text-fg-subtle">
        {t.error ? (
          <span className="text-error">{t.error}</span>
        ) : (
          <>
            <span className="truncate font-mono">{t.branch ?? `detached at ${t.head}`}</span>
            {t.ahead !== null && (
              <>
                <span aria-hidden>·</span>
                <span className="shrink-0">{t.ahead} ahead</span>
              </>
            )}
            {t.uncommitted > 0 && (
              <>
                <span aria-hidden>·</span>
                <span className="shrink-0 text-warning">{t.uncommitted} uncommitted</span>
              </>
            )}
          </>
        )}
      </span>
    </button>
  );
}
