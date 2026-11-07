import {
  AppWindow,
  Bot,
  Bug,
  ClipboardCheck,
  Database,
  FileText,
  GitBranch,
  GitPullRequest,
  LayoutGrid,
  ListChecks,
  MessagesSquare,
  Rocket,
  Search,
  ShieldCheck,
  TestTube,
  Ticket,
  Workflow,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { cn } from "@/lib/utils";

// The lucide names an `app.json`'s `icon` can take. Others show as AppWindow.
const ICONS: Record<string, LucideIcon> = {
  "app-window": AppWindow,
  bot: Bot,
  bug: Bug,
  "clipboard-check": ClipboardCheck,
  database: Database,
  "file-text": FileText,
  "git-branch": GitBranch,
  "git-pull-request": GitPullRequest,
  "layout-grid": LayoutGrid,
  "list-checks": ListChecks,
  "messages-square": MessagesSquare,
  rocket: Rocket,
  search: Search,
  "shield-check": ShieldCheck,
  "test-tube": TestTube,
  ticket: Ticket,
  workflow: Workflow,
  wrench: Wrench,
};

/** An App's icon from its `app.json` (a lucide name such as `git-pull-request`). */
export function AppIcon({ name, className }: { name: string | null; className?: string }) {
  const Icon = (name && ICONS[name]) || AppWindow;
  return <Icon className={cn("size-4 shrink-0", className)} strokeWidth={1.5} aria-hidden />;
}
