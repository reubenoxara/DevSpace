// The Apps whose pages are built into DevSpace, by id (their folder's name in
// `apps/`). An App found with no entry here is listed with that problem.
import type { AppRegistry } from "./kit/registry";
import { codeReview } from "@apps/code-review/ui";

export const APPS: AppRegistry = {
  "code-review": codeReview,
};
