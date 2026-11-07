import type { AppUi } from "@/apps/kit/registry";
import { ReportCrumb, ReportPage } from "./ReportPage";
import { ReviewsPage } from "./ReviewsPage";

/** The code review App: Reviews, and a report beside its PR's diff. */
export const codeReview: AppUi = {
  routes: [
    { index: true, element: <ReviewsPage /> },
    { path: "r/:name", element: <ReportPage />, handle: { crumb: ReportCrumb } },
  ],
};
