/**
 * The code review App (`apps/code-review`, running the `agents/code-review` runner agent).
 *
 * - Reviews (`ReviewsPage`): start a review, the runs going, the reports, and the PRs waiting on
 *   the user's review in each client repo (read by DevSpace with `gh`, `apps::github`).
 *   The waiting PRs and the reports filter by requester (the PR's author) and by client repo
 *   (`filter.ts`), kept in the URL.
 * - A report (`ReportPage`, `/apps/code-review/r/<name>`): its suggested comments on the PR's
 *   diff (approve, edit, skip), suggested replies in open threads shown under the whole
 *   conversation, questions answered into discussed notes, Revise (folds the notes into the
 *   report) and Re-review. Ask on a comment opens a read-only chat about it (`apps::chat`).
 * - Create draft review runs code-review's own `post-review.ts` (a tool that `publishes`, with
 *   `confirm`): a pending review only the user sees. Submit (Comment, Approve or Request
 *   changes) runs its `submit-review.ts` the same way, with the review text written here; a
 *   changed text is saved into `drafts/<name>.result.json` first. DevSpace itself never writes
 *   to GitHub.
 *
 * Decisions, notes, drafts and chats live in the App's data folder (`apps/code-review/out/`).
 */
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
