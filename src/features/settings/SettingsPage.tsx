/**
 * Settings: workspace folders, app details, run limits, history and notifications, and the
 * sections in sub-folders: `clients/` (Settings › Clients, a client's page under
 * `/settings/clients/<client>`, a repo's under `/settings/clients/<client>/<repo>`, Import from
 * tools under `/settings/import-clients`), `connectors/` (`/settings/connectors/<service>`: each
 * service's login and which repos are set up) and `accounts/` (`/settings/claude-accounts`).
 */
import type { ReactNode } from "react";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { useAppInfo } from "@/lib/queries";
import { HistoryCard } from "./HistoryCard";
import { NotificationsCard } from "./NotificationsCard";
import { RunLimitsCard } from "./RunLimitsCard";
import { ShellEnvCard } from "./ShellEnvCard";
import { WorkspacesCard } from "./WorkspacesCard";
import { ClaudeAccountsCard } from "./accounts/ClaudeAccounts";
import { ClientsCard } from "./clients/ClientsCard";
import { ConnectorsCard } from "./connectors/ConnectorsCard";

export function SettingsPage() {
  return (
    <Page title="Settings">
      <div className="flex flex-col gap-6">
        <WorkspacesCard />
        <ClientsCard />
        <ConnectorsCard />
        <ClaudeAccountsCard />
        <ShellEnvCard />
        <RunLimitsCard />
        <NotificationsCard />
        <HistoryCard />
        <AboutCard />
      </div>
    </Page>
  );
}

function AboutCard() {
  const { data: info, isPending, error } = useAppInfo();

  return (
    <Card>
      <CardHeader>
        <CardTitle>About</CardTitle>
        <CardDescription>Where DevSpace keeps its own data on this Mac.</CardDescription>
      </CardHeader>
      <CardContent>
        {error ? (
          <p className="text-sm text-error">Couldn't load app details: {error.message}</p>
        ) : (
          <dl className="grid grid-cols-[160px_1fr] gap-x-6 gap-y-3 text-sm">
            <Row label="Version" value={info && `v${info.version}`} loading={isPending} />
            <Row label="Data folder" value={info?.dataDir} loading={isPending} />
            <Row label="Database" value={info?.dbPath} loading={isPending} />
            <Row
              label="Schema version"
              value={info && String(info.schemaVersion)}
              loading={isPending}
            />
          </dl>
        )}
      </CardContent>
    </Card>
  );
}

function Row({ label, value, loading }: { label: string; value?: ReactNode; loading: boolean }) {
  return (
    <>
      <dt className="text-fg-muted">{label}</dt>
      <dd className="min-w-0 truncate font-mono text-fg select-text">
        {loading ? <Skeleton className="h-4 w-48" /> : value}
      </dd>
    </>
  );
}
