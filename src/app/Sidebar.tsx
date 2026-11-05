import { NavLink } from "react-router";
import {
  Activity,
  Bot,
  Boxes,
  CalendarClock,
  Settings,
  Workflow,
  type LucideIcon,
} from "lucide-react";
import { useAppInfo } from "@/lib/queries";
import { cn } from "@/lib/utils";

const NAV: { to: string; label: string; icon: LucideIcon }[] = [
  { to: "/tools", label: "Scripts", icon: Boxes },
  { to: "/agents", label: "Agents", icon: Bot },
  { to: "/pipelines", label: "Pipelines", icon: Workflow },
  { to: "/runs", label: "Runs", icon: Activity },
  { to: "/schedules", label: "Schedules", icon: CalendarClock },
];

export function Sidebar() {
  const { data: info } = useAppInfo();

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-border bg-bg-subtle select-none">
      {/* Space for the macOS traffic lights; dragging here moves the window. */}
      <div data-tauri-drag-region className="h-13 shrink-0" />

      <div className="flex items-center gap-2.5 px-4 pb-4">
        <Logo />
        <span className="text-base font-semibold tracking-tight">DevSpace</span>
      </div>

      <nav aria-label="Main" className="flex flex-1 flex-col gap-0.5 px-2">
        {NAV.map((item) => (
          <SidebarLink key={item.to} {...item} />
        ))}
      </nav>

      <div className="flex flex-col gap-0.5 px-2 pb-2">
        <SidebarLink to="/settings" label="Settings" icon={Settings} />
      </div>
      <div className="border-t border-border px-4 py-3 font-mono text-xs text-fg-subtle">
        {info ? `v${info.version}` : " "}
      </div>
    </aside>
  );
}

function SidebarLink({ to, label, icon: Icon }: { to: string; label: string; icon: LucideIcon }) {
  return (
    <NavLink
      to={to}
      className={({ isActive }) =>
        cn(
          "focus-ring flex h-8 items-center gap-2.5 rounded-sm px-2 text-sm text-fg-muted transition-colors hover:bg-bg-hover hover:text-fg",
          isActive && "bg-bg-hover font-medium text-fg",
        )
      }
    >
      <Icon className="size-4" strokeWidth={1.5} />
      {label}
    </NavLink>
  );
}

function Logo() {
  return (
    <svg viewBox="0 0 24 24" className="size-6" aria-hidden>
      <rect width="24" height="24" rx="6" className="fill-fg" />
      <path
        d="M7 8.5 10.5 12 7 15.5M12.5 15.5H17"
        className="stroke-bg"
        strokeWidth="1.75"
        strokeLinecap="round"
        strokeLinejoin="round"
        fill="none"
      />
    </svg>
  );
}
