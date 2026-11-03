import { create } from "zustand";

export type ToastVariant = "default" | "success" | "error";

export type ToastItem = {
  id: number;
  title: string;
  description?: string;
  variant: ToastVariant;
};

type ToastStore = {
  toasts: ToastItem[];
  add: (toast: Omit<ToastItem, "id">) => void;
  remove: (id: number) => void;
};

let nextId = 1;

export const useToastStore = create<ToastStore>((set) => ({
  toasts: [],
  add: (toast) => set((s) => ({ toasts: [...s.toasts, { ...toast, id: nextId++ }] })),
  remove: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

/** Shows a toast. `<Toaster />` must be mounted at the app root. */
export function toast(
  title: string,
  options: { description?: string; variant?: ToastVariant } = {},
) {
  useToastStore.getState().add({ title, variant: "default", ...options });
}
