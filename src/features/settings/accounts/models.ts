import type { ModelChoice } from "@/lib/ipc";

/** A model's name from the list, else the model as it was saved. */
export function modelLabel(models: ModelChoice[] | undefined, value: string): string {
  return models?.find((m) => m.value === value)?.label ?? value;
}
