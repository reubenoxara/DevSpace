import { Link, Outlet, useLocation, useParams } from "react-router";
import { LayoutGrid, SearchX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { AppContext } from "./context";
import { useApp } from "./queries";

/** The id in `/apps/<id>/…`. */
function useAppIdFromPath(): string {
  return decodeURIComponent(useLocation().pathname.split("/")[2] ?? "");
}

function BackToApps() {
  return (
    <Button asChild variant="primary">
      <Link to="/apps">Back to Apps</Link>
    </Button>
  );
}

/** Wraps a registered App's pages: finds the App and gives it to them (`useCurrentApp`). */
export function AppFrame({ id }: { id: string }) {
  const { app, isPending, error } = useApp(id);
  if (isPending) {
    return (
      <div className="mx-auto w-full max-w-[1200px] px-8 py-10" aria-busy="true">
        <Skeleton className="h-10 w-72" />
        <Skeleton className="mt-3 h-5 w-[480px]" />
      </div>
    );
  }
  if (!app) {
    return (
      <Page title="App not found">
        <EmptyState
          icon={SearchX}
          title={error ? "Couldn't list the Apps" : "This App isn't installed"}
          description={
            error
              ? error.message
              : `No apps/${id}/app.json was found in your workspace folders, so its pages have nothing to run.`
          }
          action={<BackToApps />}
        />
      </Page>
    );
  }
  return (
    <AppContext.Provider value={app}>
      <Outlet />
    </AppContext.Provider>
  );
}

/** `/apps/<id>` for an App with no pages built into DevSpace. */
export function NoPagesPage() {
  const { appId } = useParams();
  const { app, isPending } = useApp(appId);
  if (isPending) return null;
  return (
    <Page title={app?.name ?? appId ?? "App"} description={app?.description ?? undefined}>
      <EmptyState
        icon={app ? LayoutGrid : SearchX}
        title={app ? "This App has no pages yet" : "App not found"}
        description={
          app
            ? `DevSpace has no pages registered for the id ${app.id}. An App's pages are built into DevSpace, in src/apps/${app.id}/.`
            : "No app.json with this id was found in your workspace folders."
        }
        action={<BackToApps />}
      />
    </Page>
  );
}

/** The App's name in the breadcrumbs, a link back to its first page unless that's the page shown. */
export function AppCrumb() {
  const id = useAppIdFromPath();
  const { app } = useApp(id);
  const location = useLocation();
  const home = `/apps/${encodeURIComponent(id)}`;
  const name = app?.name ?? id;
  return location.pathname.replace(/\/$/, "") === home ? (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {name}
    </span>
  ) : (
    <Link to={home} className="focus-ring rounded-sm text-fg-muted transition-colors hover:text-fg">
      {name}
    </Link>
  );
}
