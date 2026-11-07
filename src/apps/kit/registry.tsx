import type { RouteObject } from "react-router";
import { NotFound } from "@/app/NotFound";
import { AppCrumb, AppFrame, NoPagesPage } from "./AppFrame";
import { AppsPage } from "./AppsPage";

/**
 * An App's pages, built into DevSpace: routes under `/apps/<id>`, with an
 * index route for its first page. Each route's `handle.crumb` adds to the
 * breadcrumbs after `Apps / <App name>`. They read their App with
 * `useCurrentApp()`.
 */
export type AppUi = { routes: RouteObject[] };

/** App id (its folder's name in `apps/`) → its pages. */
export type AppRegistry = Record<string, AppUi>;

/**
 * The `/apps` routes: the Apps page, each registered App's pages, and a page
 * saying an App has none yet.
 */
export function appRoutes(registry: AppRegistry): RouteObject {
  return {
    path: "apps",
    handle: { crumb: "Apps" },
    children: [
      { index: true, element: <AppsPage registered={Object.keys(registry)} /> },
      ...Object.entries(registry).map(([id, ui]): RouteObject => ({
        path: id,
        element: <AppFrame id={id} />,
        handle: { crumb: AppCrumb },
        children: [
          ...ui.routes,
          { path: "*", element: <NotFound />, handle: { crumb: "Not found" } },
        ],
      })),
      { path: ":appId/*", element: <NoPagesPage />, handle: { crumb: AppCrumb } },
    ],
  };
}
