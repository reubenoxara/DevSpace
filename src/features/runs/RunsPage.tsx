import { Page } from "@/components/ui/page";
import { RunHistory } from "./RunHistory";

export function RunsPage() {
  return (
    <Page title="Runs" description="Every run of every tool, newest first.">
      <RunHistory
        emptyTitle="No runs yet"
        emptyDescription="Runs started from the app, the menu bar or a schedule will show up here with their logs."
      />
    </Page>
  );
}
