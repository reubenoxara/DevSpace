import { Fragment } from "react";
import { Link, useMatches } from "react-router";
import type { RouteHandle } from "./routes";

/** Window-dragging top bar with breadcrumbs from the matched routes' `handle.crumb`. */
export function TopBar() {
  const crumbs = useMatches().flatMap((m) => {
    const crumb = (m.handle as RouteHandle | undefined)?.crumb;
    return crumb ? [{ crumb, path: m.pathname, id: m.id }] : [];
  });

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
        {crumbs.map(({ crumb: Crumb, path, id }, i) => {
          const last = i === crumbs.length - 1;
          return (
            <Fragment key={id}>
              <span data-tauri-drag-region className="text-fg-subtle">
                /
              </span>
              {typeof Crumb !== "string" ? (
                <Crumb />
              ) : last ? (
                <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
                  {Crumb}
                </span>
              ) : (
                <Link
                  to={path}
                  className="focus-ring rounded-sm text-fg-muted transition-colors hover:text-fg"
                >
                  {Crumb}
                </Link>
              )}
            </Fragment>
          );
        })}
      </nav>
    </header>
  );
}
