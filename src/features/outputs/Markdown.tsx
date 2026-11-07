import type { ComponentProps } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { toast } from "@/components/ui/toast-store";
import { ipc } from "@/lib/ipc";
import { cn } from "@/lib/utils";

/**
 * Web links open in the default browser; the app window never navigates away.
 * `onLocal` takes any other link (a file beside the one shown) and says
 * whether it handled it.
 */
function Link({
  href,
  children,
  onLocal,
}: ComponentProps<"a"> & { onLocal?: (href: string) => boolean }) {
  const web = !!href && /^https?:\/\//.test(href);
  const local = !web && !!href && !!onLocal;
  return (
    <a
      href={href}
      title={href}
      onClick={(e) => {
        e.preventDefault();
        if (local && onLocal(href)) return;
        if (web)
          void ipc
            .openUrl(href)
            .catch((err: Error) =>
              toast("Couldn't open the link", { description: err.message, variant: "error" }),
            );
      }}
      className={cn(
        "text-accent underline-offset-2",
        web || local ? "cursor-pointer hover:underline" : "cursor-default",
      )}
    >
      {children}
    </a>
  );
}

// Vercel-style prose from the design tokens.
const components: Components = {
  h1: (p) => <h1 className="mt-8 mb-3 text-2xl font-semibold tracking-tight first:mt-0" {...p} />,
  h2: (p) => (
    <h2
      className="mt-8 mb-3 border-b border-border pb-2 text-xl font-semibold tracking-tight first:mt-0"
      {...p}
    />
  ),
  h3: (p) => <h3 className="mt-6 mb-2 text-base font-semibold first:mt-0" {...p} />,
  h4: (p) => <h4 className="mt-4 mb-2 text-sm font-semibold" {...p} />,
  p: (p) => <p className="my-3 leading-6" {...p} />,
  a: Link,
  ul: (p) => <ul className="my-3 list-disc space-y-1 pl-6 marker:text-fg-subtle" {...p} />,
  ol: (p) => <ol className="my-3 list-decimal space-y-1 pl-6 marker:text-fg-subtle" {...p} />,
  li: (p) => <li className="leading-6" {...p} />,
  blockquote: (p) => (
    <blockquote className="my-3 border-l-2 border-border-strong pl-4 text-fg-muted" {...p} />
  ),
  hr: () => <hr className="my-6 border-border" />,
  code: ({ className, ...p }) => (
    <code
      className={cn(
        "rounded-[4px] border border-border bg-bg-subtle px-1 py-0.5 font-mono text-[12px]",
        className,
      )}
      {...p}
    />
  ),
  pre: (p) => (
    <pre
      className="my-3 overflow-x-auto rounded-md border border-border bg-bg-subtle p-3 font-mono text-[12px] leading-5 [&_code]:border-0 [&_code]:bg-transparent [&_code]:p-0"
      {...p}
    />
  ),
  table: (p) => (
    <div className="my-4 overflow-x-auto rounded-md border border-border">
      <table className="w-full border-collapse text-[13px]" {...p} />
    </div>
  ),
  thead: (p) => <thead className="bg-bg-subtle text-fg-muted" {...p} />,
  th: (p) => <th className="border-b border-border px-3 py-2 text-left font-medium" {...p} />,
  td: (p) => <td className="border-b border-border px-3 py-2 align-top last:border-b-0" {...p} />,
  input: (p) => <input {...p} disabled className="mr-1.5 align-middle accent-accent" />,
  img: ({ alt }) => <span className="text-fg-subtle">[image: {alt}]</span>,
};

/** A report, rendered. Raw HTML in it is shown as text, never run. */
export function Markdown({
  text,
  className,
  onLocalLink,
}: {
  text: string;
  className?: string;
  /** Takes links that aren't web links; returns whether it handled one. */
  onLocalLink?: (href: string) => boolean;
}) {
  const withLinks: Components = onLocalLink
    ? { ...components, a: (p) => <Link {...p} onLocal={onLocalLink} /> }
    : components;
  return (
    <div className={cn("max-w-[78ch] text-sm text-fg select-text", className)}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={withLinks}>
        {text}
      </ReactMarkdown>
    </div>
  );
}
