/**
 * The app shell: the sidebar (Home with the needs-you count, Apps with each App beneath it,
 * Scripts, Agents, Plugins, Pipelines, Runs, Schedules, Settings), the top bar's breadcrumbs
 * from each route's `handle.crumb`, and the page outlet. Routes are in `routes.tsx`; DevSpace
 * opens on Home. Navigation asked for by a notification click or the menu bar arrives here.
 */
import { useEffect } from "react";
import { Outlet, useNavigate } from "react-router";
import { ipc } from "@/lib/ipc";
import { useProjectsChangedListener } from "@/lib/queries";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";

/** Shows pages a notification click or the menu bar asks for. */
function useNavigationRequests() {
  const navigate = useNavigate();
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const go = (path: string) => void navigate(path);
    ipc
      .onNavigate(go)
      .then((fn) => (cancelled ? fn() : (unlisten = fn)))
      .catch(() => {
        // Not inside Tauri: nothing to listen to.
      });
    // One that came before this page was ready, e.g. a click that launched the app.
    void ipc
      .takeNavigation()
      .then((path) => path && go(path))
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [navigate]);
}

export function AppShell() {
  useProjectsChangedListener();
  useNavigationRequests();

  return (
    <div className="flex h-full">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar />
        <main className="min-h-0 flex-1 overflow-y-auto">
          <Outlet />
        </main>
      </div>
    </div>
  );
}
