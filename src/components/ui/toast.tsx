import { Toast as ToastPrimitive } from "radix-ui";
import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { useToastStore } from "./toast-store";

const ICONS = {
  default: <Info className="size-4 text-fg-muted" strokeWidth={1.5} />,
  success: <CircleCheck className="size-4 text-success" strokeWidth={1.5} />,
  error: <CircleAlert className="size-4 text-error" strokeWidth={1.5} />,
};

/** Mount once at the app root. */
export function Toaster() {
  const { toasts, remove } = useToastStore();
  return (
    <ToastPrimitive.Provider duration={5000}>
      {toasts.map((t) => (
        <ToastPrimitive.Root
          key={t.id}
          onOpenChange={(open) => !open && remove(t.id)}
          className="flex w-80 items-start gap-3 rounded-md bg-bg-subtle p-4 shadow-popover"
        >
          <span className="mt-0.5">{ICONS[t.variant]}</span>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <ToastPrimitive.Title className="text-sm font-medium text-fg">
              {t.title}
            </ToastPrimitive.Title>
            {t.description && (
              <ToastPrimitive.Description className="text-sm text-fg-muted">
                {t.description}
              </ToastPrimitive.Description>
            )}
          </div>
          <ToastPrimitive.Close
            className="focus-ring rounded-sm text-fg-muted hover:text-fg"
            aria-label="Dismiss"
          >
            <X className="size-4" strokeWidth={1.5} />
          </ToastPrimitive.Close>
        </ToastPrimitive.Root>
      ))}
      <ToastPrimitive.Viewport className="fixed right-4 bottom-4 z-[100] flex flex-col gap-2 outline-none" />
    </ToastPrimitive.Provider>
  );
}
