import { CalendarClock } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";

export function SchedulesPage() {
  return (
    <Page
      title="Schedules"
      description="Tools that run on their own, even when DevSpace is closed."
    >
      <EmptyState
        icon={CalendarClock}
        title="No schedules"
        description="Open a tool and add a schedule to run it every day, on weekdays or every few minutes."
      />
    </Page>
  );
}
