import { Activity } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";

export function RunsPage() {
  return (
    <Page title="Runs" description="Every run of every tool, newest first.">
      <EmptyState
        icon={Activity}
        title="No runs yet"
        description="Runs started from the app, the menu bar or a schedule will show up here with their logs."
      />
    </Page>
  );
}
