import type { ReactNode } from "react";
import { FolderPlus } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { useAppInfo } from "@/lib/queries";

export function SettingsPage() {
  return (
    <Page title="Settings">
      <div className="flex flex-col gap-6">
        <WorkspacesCard />
        <AboutCard />
      </div>
    </Page>
  );
}

function WorkspacesCard() {
  return (
    <Card>
      <CardHeader>
        <CardTitle>Workspace folders</CardTitle>
        <CardDescription>
          Folders DevSpace scans for <code className="font-mono text-fg">devspace.json</code>{" "}
          manifests.
        </CardDescription>
      </CardHeader>
      <CardContent>
        <div className="rounded-sm border border-dashed border-border px-4 py-6 text-center text-sm text-fg-muted">
          No folders added.
        </div>
      </CardContent>
      <CardFooter>
        <span>DevSpace never writes to these folders.</span>
        <Button size="sm" disabled>
          <FolderPlus strokeWidth={1.5} />
          Add folder
        </Button>
      </CardFooter>
    </Card>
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
