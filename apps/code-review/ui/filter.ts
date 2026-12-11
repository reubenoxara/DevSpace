// The Reviews page's filter: who asked for the review (the PR's author) and the client repo.
// It lives in the URL (`?requester=bob&client=Acme_Site`), so coming back from a report keeps it.
import { useSearchParams } from "react-router";
import type { WaitingRepo } from "@/lib/ipc";
import type { ReportEntry } from "./names";

export interface ReviewFilter {
  /** A GitHub login, or "" for anyone. */
  requester: string;
  /** A client repo as DevSpace's clients name it (`Acme_Site`), or "" for all. */
  client: string;
}

export const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export const isFiltering = (f: ReviewFilter) => !!f.requester || !!f.client;

/** The filter in the URL, and a way to change part of it. */
export function useReviewFilter(): [ReviewFilter, (patch: Partial<ReviewFilter>) => void] {
  const [params, setParams] = useSearchParams();
  const filter = { requester: params.get("requester") ?? "", client: params.get("client") ?? "" };
  const change = (patch: Partial<ReviewFilter>) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        for (const [key, value] of Object.entries(patch)) {
          if (value) next.set(key, value);
          else next.delete(key);
        }
        return next;
      },
      { replace: true },
    );
  return [filter, change];
}

/** The waiting repos the filter keeps, each with only the PRs its requester opened. */
export function filterWaiting(repos: WaitingRepo[], filter: ReviewFilter): WaitingRepo[] {
  return repos
    .filter((r) => !filter.client || same(r.repo, filter.client))
    .map((r) =>
      filter.requester
        ? { ...r, pulls: r.pulls.filter((p) => same(p.author, filter.requester)) }
        : r,
    );
}

/**
 * The reports the filter keeps. A report is named by its repository, not its client, so it
 * counts for every client repo on that repository. `authors` has each report's PR author once
 * its PR has been read; until then a requester filter leaves the report out.
 */
export function filterReports(
  reports: ReportEntry[],
  filter: ReviewFilter,
  repos: WaitingRepo[],
  authors: Map<string, string | null>,
): ReportEntry[] {
  const slugs = repos.filter((r) => same(r.repo, filter.client)).map((r) => r.slug);
  return reports.filter(
    (r) =>
      (!filter.client || slugs.some((slug) => same(slug, r.slug))) &&
      (!filter.requester || same(authors.get(r.name) ?? "", filter.requester)),
  );
}

/** Everyone with a PR waiting or reviewed, by login. */
export function requesters(repos: WaitingRepo[], authors: Map<string, string | null>): string[] {
  const logins = new Map<string, string>();
  const all = [...repos.flatMap((r) => r.pulls.map((p) => p.author)), ...authors.values()];
  for (const login of all)
    if (login && !logins.has(login.toLowerCase())) logins.set(login.toLowerCase(), login);
  return [...logins.values()].sort((a, b) => a.localeCompare(b));
}
