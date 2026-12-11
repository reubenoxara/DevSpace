import { X } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { WaitingRepo } from "@/lib/ipc";
import { isFiltering, requesters, same, type ReviewFilter } from "./filter";

const ANY = "__any__";

/** The two pickers, and Clear while either is set. */
export function ReviewFilters({
  filter,
  onChange,
  repos,
  authors,
}: {
  filter: ReviewFilter;
  onChange: (patch: Partial<ReviewFilter>) => void;
  repos: WaitingRepo[];
  authors: Map<string, string | null>;
}) {
  // What's chosen stays in its list even when nothing there has it any more.
  const people = requesters(repos, authors);
  if (filter.requester && !people.some((p) => same(p, filter.requester)))
    people.unshift(filter.requester);
  const clients = repos.map((r) => ({ repo: r.repo, client: r.client }));
  if (filter.client && !clients.some((c) => same(c.repo, filter.client)))
    clients.unshift({ repo: filter.client, client: "" });
  if (people.length === 0 && clients.length === 0) return null;
  const chosen = (value: string, options: string[]) => options.find((o) => same(o, value)) ?? ANY;
  return (
    <div role="group" aria-label="Filter reviews" className="flex flex-wrap items-center gap-3">
      <span className="text-[13px] text-fg-muted">Filter</span>
      <Select
        value={chosen(filter.requester, people)}
        onValueChange={(v) => onChange({ requester: v === ANY ? "" : v })}
      >
        <SelectTrigger aria-label="Requester" className="w-52">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ANY}>Any requester</SelectItem>
          {people.map((p) => (
            <SelectItem key={p} value={p}>
              {p}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Select
        value={chosen(
          filter.client,
          clients.map((c) => c.repo),
        )}
        onValueChange={(v) => onChange({ client: v === ANY ? "" : v })}
      >
        <SelectTrigger aria-label="Client" className="w-64">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={ANY}>All clients</SelectItem>
          {clients.map((c) => (
            <SelectItem key={c.repo} value={c.repo}>
              {c.client && <span className="text-fg-subtle">{c.client} ›</span>}{" "}
              <span className="font-mono">{c.repo}</span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {isFiltering(filter) && (
        <Button size="sm" variant="ghost" onClick={() => onChange({ requester: "", client: "" })}>
          <X strokeWidth={1.5} />
          Clear
        </Button>
      )}
    </div>
  );
}
