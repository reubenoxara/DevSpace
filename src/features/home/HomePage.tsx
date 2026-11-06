import type { ReactNode } from "react";
import { Link } from "react-router";
import {
  ArrowRight,
  CircleCheck,
  CircleDashed,
  CirclePause,
  CircleX,
  FileWarning,
  FolderPlus,
  Gauge,
  Hand,
  MessageCircleQuestion,
  SearchX,
  ShieldAlert,
  ShieldCheck,
  type LucideIcon,
  KeyRound,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import { formatCost, plural } from "@/features/agents/format";
import { formatDateTime, formatDuration } from "@/features/runs/format";
import { useNow } from "@/features/runs/useNow";
import type {
  AccountState,
  ActiveRun,
  ComingUp,
  HomeSummary,
  NeedKind,
  NeedsYou,
  WeekSummary,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { formatClock, formatShare, formatWait, KIND_LABEL, OPEN_LABEL } from "./format";
import { useHomeListeners, useHomeSummary, useResumeAccount } from "./queries";

/**
 * What needs the user, what's running and how things are going. Every row
 * opens the page where it's answered; Home itself approves or continues
 * nothing (Resume now only lifts a rate-limit pause, as on the Runs page).
 */
export function HomePage() {
  useHomeListeners();
  const home = useHomeSummary();

  if (home.isPending) {
    return (
      <Page title="Home">
        <div aria-busy="true" className="flex flex-col gap-3">
          <Skeleton className="h-6 w-40" />
          <Skeleton className="h-24 w-full" />
          <Skeleton className="h-24 w-full" />
        </div>
      </Page>
    );
  }
  if (!home.data) {
    return (
      <Page title="Home">
        <EmptyState
          icon={SearchX}
          title="Couldn't read what's going on"
          description={home.error?.message ?? "Try again in a moment."}
          action={<Button onClick={() => void home.refetch()}>Try again</Button>}
        />
      </Page>
    );
  }
  return (
    <Page title="Home">
      <HomeContent home={home.data} />
    </Page>
  );
}

function HomeContent({ home }: { home: HomeSummary }) {
  // Every second while runs go, for their elapsed times; else for "waiting" times.
  const now = useNow(true, home.running > 0 ? 1000 : 15_000);
  const { setup } = home;
  if (setup.workspaces === 0) {
    return (
      <EmptyState
        icon={FolderPlus}
        title="Add a workspace folder first"
        description="DevSpace finds your scripts and agents in the folders you add in Settings, such as the one that holds your tools' repositories. Your clients' settings go there too, under Clients."
        action={
          <Button asChild variant="primary">
            <Link to="/settings">Open Settings</Link>
          </Button>
        }
      />
    );
  }
  if (setup.projects === 0) {
    return (
      <EmptyState
        icon={SearchX}
        title="No tools found yet"
        description="DevSpace looks for devspace.json manifests up to four folders deep in your workspace folders. Add one for a tool, or add the folder that holds DevSpace's manifests."
        action={
          <Button asChild>
            <Link to="/settings">Workspace folders</Link>
          </Button>
        }
      />
    );
  }

  return (
    <div className="flex flex-col gap-10">
      {setup.projectsWithErrors > 0 && (
        <p className="text-sm text-warning">
          {plural(setup.projectsWithErrors, "project has", "projects have")} manifest problems;
          their tools can't run until they're fixed.{" "}
          <Link to="/tools" className="text-accent hover:underline">
            See Scripts
          </Link>
        </p>
      )}
      <NeedsYouSection items={home.needsYou} now={now} />
      <div className="grid grid-cols-1 gap-6 lg:grid-cols-[3fr_2fr]">
        <RunningSection home={home} now={now} />
        <AccountsSection accounts={home.accounts} perAccount={home.perAccountLimit} />
      </div>
      <ComingUpSection items={home.comingUp} />
      <WeekSection week={home.week} />
    </div>
  );
}

function Section({
  id,
  title,
  count,
  link,
  children,
}: {
  id: string;
  title: string;
  count?: number;
  link?: { to: string; label: string };
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col gap-3">
      <div className="flex items-center gap-2">
        <h2 id={id} className="text-base font-semibold tracking-tight">
          {title}
        </h2>
        {count !== undefined && count > 0 && (
          <span className="font-mono text-xs text-fg-muted">{count}</span>
        )}
        {link && (
          <Link
            to={link.to}
            className="focus-ring ml-auto inline-flex items-center gap-1 rounded-sm text-sm text-fg-muted transition-colors hover:text-fg"
          >
            {link.label}
            <ArrowRight className="size-4" strokeWidth={1.5} />
          </Link>
        )}
      </div>
      {children}
    </section>
  );
}

const KIND_ICON: Record<NeedKind, LucideIcon> = {
  paused: CirclePause,
  gate: Hand,
  approval: ShieldCheck,
  question: MessageCircleQuestion,
  cap: Gauge,
  failed: CircleX,
  lost: CircleDashed,
  refusals: ShieldAlert,
  incomplete: FileWarning,
  tokenExpiry: KeyRound,
};

const KIND_TONE: Record<NeedKind, "warning" | "error" | "accent"> = {
  paused: "warning",
  gate: "accent",
  approval: "accent",
  question: "accent",
  cap: "warning",
  failed: "error",
  lost: "error",
  refusals: "warning",
  incomplete: "warning",
  tokenExpiry: "warning",
};

const TONE_TEXT = { warning: "text-warning", error: "text-error", accent: "text-accent" };

function NeedsYouSection({ items, now }: { items: NeedsYou[]; now: number }) {
  return (
    <Section id="home-needs-you" title="Needs you" count={items.length}>
      {items.length === 0 ? (
        <Card className="flex items-center gap-3 px-4 py-4 text-sm text-fg-muted">
          <CircleCheck className="size-4 text-success" strokeWidth={1.5} />
          Nothing needs you. Gates, questions, failed runs and refused calls will show here.
        </Card>
      ) : (
        <Card>
          <ul className="divide-y divide-border">
            {items.map((item) => (
              <NeedsYouRow key={item.key} item={item} now={now} />
            ))}
          </ul>
        </Card>
      )}
    </Section>
  );
}

function NeedsYouRow({ item, now }: { item: NeedsYou; now: number }) {
  const Icon = KIND_ICON[item.kind];
  const tone = KIND_TONE[item.kind];
  const resume = useResumeAccount();
  const action = item.action;
  return (
    <li className="flex items-center gap-3 px-4 py-3 text-[13px]" aria-label={item.title}>
      <Icon className={cn("size-4 shrink-0", TONE_TEXT[tone])} strokeWidth={1.5} />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate font-medium text-fg">{item.title}</span>
          <Badge variant={tone}>{KIND_LABEL[item.kind]}</Badge>
        </div>
        <div className="flex min-w-0 items-center gap-2 text-fg-muted">
          {item.ticket && <span className="font-mono text-xs text-fg">{item.ticket}</span>}
          {item.detail && <span className="truncate">{item.detail}</span>}
        </div>
      </div>
      <span className="shrink-0 text-xs text-fg-muted">
        {item.since ? (
          <span title={formatDateTime(item.since)}>
            waiting {formatWait(now - Date.parse(item.since))}
          </span>
        ) : item.until && item.kind !== "tokenExpiry" ? (
          <span title={formatDateTime(item.until)}>until {formatClock(item.until)}</span>
        ) : null}
      </span>
      {action?.kind === "resumeAccount" ? (
        <Button
          size="sm"
          disabled={resume.isPending}
          onClick={() =>
            resume.mutate(action.account, {
              onError: (err) =>
                toast("Couldn't resume the account", {
                  description: err.message,
                  variant: "error",
                }),
            })
          }
        >
          Resume now
        </Button>
      ) : (
        <Button asChild size="sm">
          <Link to={item.link}>{OPEN_LABEL[item.kind]}</Link>
        </Button>
      )}
    </li>
  );
}

function RunningSection({ home, now }: { home: HomeSummary; now: number }) {
  const { running, queued, active } = home;
  const shown = active.length;
  const more = running + queued - shown;
  const title =
    running + queued === 0
      ? "Running and queued"
      : `${running} running${queued ? ` · ${queued} queued` : ""}`;
  return (
    <Section id="home-running" title={title} link={{ to: "/runs?status=running", label: "Runs" }}>
      <Card>
        {shown === 0 ? (
          <p className="px-4 py-4 text-sm text-fg-muted">
            {home.setup.runs === 0
              ? "Nothing has run yet. Run a script from Scripts or an agent from Agents."
              : "Nothing is running."}
          </p>
        ) : (
          <ul className="divide-y divide-border">
            {active.map((run) => (
              <ActiveRow key={run.runId} run={run} now={now} />
            ))}
            {more > 0 && (
              <li className="px-4 py-2 text-xs text-fg-muted">
                and {more} more on the{" "}
                <Link to="/runs?status=running" className="text-accent hover:underline">
                  Runs page
                </Link>
              </li>
            )}
          </ul>
        )}
      </Card>
    </Section>
  );
}

function ActiveRow({ run, now }: { run: ActiveRun; now: number }) {
  return (
    <li className="flex items-center gap-3 px-4 py-2.5 text-[13px]">
      <StatusDot status={run.status === "running" ? "running" : "queued"} showLabel={false} />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="flex min-w-0 items-center gap-2">
          <Link to={`/runs/${run.runId}`} className="truncate font-medium hover:underline">
            {run.toolName}
          </Link>
          {run.ticket && <span className="font-mono text-xs">{run.ticket}</span>}
          {run.client && (
            <span className="truncate font-mono text-xs text-fg-muted">{run.client}</span>
          )}
        </div>
        {run.status === "queued" && run.reason && (
          <span className="truncate text-xs text-fg-muted">{run.reason}</span>
        )}
      </div>
      <span className="shrink-0 font-mono text-xs text-fg-muted">
        {run.status === "running" && run.startedAt
          ? formatDuration(now - Date.parse(run.startedAt))
          : "queued"}
      </span>
    </li>
  );
}

/** Runs with no account go through Claude Code's own login, queued as `default`. */
function isOwnLogin(a: AccountState) {
  return !a.devspace && a.name === "default";
}

function AccountsSection({
  accounts,
  perAccount,
}: {
  accounts: AccountState[];
  perAccount: number;
}) {
  return (
    <Section
      id="home-accounts"
      title="Claude accounts"
      link={{ to: "/settings/claude-accounts", label: "Settings" }}
    >
      <Card className="flex flex-col">
        {accounts.length === 0 ? (
          <p className="px-4 py-4 text-sm text-fg-muted">No agent runs in the last 7 days.</p>
        ) : (
          <ul className="divide-y divide-border">
            {accounts.map((a) => (
              <li
                key={a.name}
                aria-label={a.name}
                className="flex items-center gap-3 px-4 py-2.5 text-[13px]"
              >
                <span className="flex min-w-0 flex-1 items-baseline gap-2">
                  {isOwnLogin(a) ? (
                    <>
                      <span className="truncate">Claude Code's own login</span>
                      <span className="truncate text-xs text-fg-muted">no account chosen</span>
                    </>
                  ) : (
                    <>
                      <span className="truncate font-mono">{a.name}</span>
                      {a.devspace && (
                        <span className="truncate text-xs text-fg-muted">
                          {a.model ?? "Default model"} · {a.effort ?? "default effort"}
                        </span>
                      )}
                    </>
                  )}
                </span>
                <span className="text-fg-muted">
                  {a.running}
                  {perAccount > 0 && ` of ${perAccount}`} going
                  {a.queued > 0 && ` · ${a.queued} queued`}
                </span>
                {a.pausedUntil && (
                  <Badge variant="warning" title={formatDateTime(a.pausedUntil)}>
                    Paused until {formatClock(a.pausedUntil)}
                  </Badge>
                )}
              </li>
            ))}
          </ul>
        )}
        <p className="border-t border-border px-4 py-2 text-xs text-fg-subtle">
          How much of each account's five-hour window is used isn't estimated yet.
        </p>
      </Card>
    </Section>
  );
}

function ComingUpSection({ items }: { items: ComingUp[] }) {
  return (
    <Section
      id="home-coming-up"
      title="Coming up today"
      link={{ to: "/schedules", label: "Schedules" }}
    >
      <Card>
        {items.length === 0 ? (
          <p className="px-4 py-4 text-sm text-fg-muted">Nothing else is scheduled today.</p>
        ) : (
          <ul className="divide-y divide-border">
            {items.map((c) => (
              <li key={c.scheduleId} className="flex items-center gap-3 px-4 py-2.5 text-[13px]">
                <span className="w-24 shrink-0 font-mono text-xs text-fg">
                  {c.at ? formatClock(c.at) : `Every ${c.everyMinutes}m`}
                </span>
                <span className="truncate font-medium">{c.toolName}</span>
                {c.name && <span className="truncate text-fg-muted">{c.name}</span>}
                {c.client && (
                  <span className="ml-auto shrink-0 font-mono text-xs text-fg-muted">
                    {c.client}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </Card>
    </Section>
  );
}

function WeekSection({ week }: { week: WeekSummary }) {
  const finished = week.succeeded + week.failed;
  const [first, ...rest] = week.tickets;
  return (
    <Section id="home-week" title="This week">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Tile
          to="/runs"
          label="Runs"
          value={String(week.runs)}
          note={week.failed ? `${week.failed} failed` : "since Monday"}
        />
        <Tile
          to="/runs?status=succeeded"
          label="Succeeded"
          value={formatShare(week.successShare)}
          note={finished ? `${week.succeeded} of ${finished} finished` : "nothing finished yet"}
        />
        <Tile
          to="/runs?view=spend&period=4w"
          label="Agent spend"
          value={formatCost(week.spendUsd)}
          note={plural(week.sessions, "session")}
        />
        <Tile
          to={week.tickets.length === 1 ? `/runs?q=${encodeURIComponent(first)}` : "/runs"}
          label="Tickets"
          value={String(week.tickets.length)}
          note={
            first
              ? rest.length
                ? `${first} and ${rest.length} more`
                : first
              : "none named in runs"
          }
        />
      </div>
    </Section>
  );
}

function Tile({
  to,
  label,
  value,
  note,
}: {
  to: string;
  label: string;
  value: string;
  note: string;
}) {
  return (
    <Link
      to={to}
      aria-label={`${label}: ${value}, ${note}`}
      className="focus-ring flex flex-col gap-1 rounded-md border border-border bg-bg-subtle p-4 transition-colors hover:border-border-strong"
    >
      <span className="text-xs text-fg-muted">{label}</span>
      <span className="font-mono text-2xl font-semibold tracking-tight">{value}</span>
      <span className="truncate text-xs text-fg-subtle">{note}</span>
    </Link>
  );
}
