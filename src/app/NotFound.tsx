import { Link } from "react-router";
import { SearchX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";

export function NotFound() {
  return (
    <Page title="Not found">
      <EmptyState
        icon={SearchX}
        title="This page doesn't exist"
        description="It may have been moved, or the tool it belonged to was removed."
        action={
          <Button asChild variant="primary">
            <Link to="/tools">Back to Scripts</Link>
          </Button>
        }
      />
    </Page>
  );
}
