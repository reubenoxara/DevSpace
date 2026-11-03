import { Fragment } from "react";
import { useMatches } from "react-router";
import type { RouteHandle } from "./routes";

/** Window-dragging top bar with breadcrumbs from the matched routes' `handle.crumb`. */
export function TopBar() {
  const crumbs = useMatches()
    .map((m) => (m.handle as RouteHandle | undefined)?.crumb)
    .filter((c): c is string => Boolean(c));

  return (
    <header
      data-tauri-drag-region
      className="flex h-13 shrink-0 items-center border-b border-border px-6 select-none"
    >
      <nav
        aria-label="Breadcrumb"
        data-tauri-drag-region
        className="flex items-center gap-2 text-sm"
      >
        <span data-tauri-drag-region className="text-fg-muted">
          DevSpace
        </span>
        {crumbs.map((crumb, i) => (
          <Fragment key={crumb}>
            <span data-tauri-drag-region className="text-fg-subtle">
              /
            </span>
            <span
              data-tauri-drag-region
              aria-current={i === crumbs.length - 1 ? "page" : undefined}
              className={i === crumbs.length - 1 ? "font-medium text-fg" : "text-fg-muted"}
            >
              {crumb}
            </span>
          </Fragment>
        ))}
      </nav>
    </header>
  );
}
