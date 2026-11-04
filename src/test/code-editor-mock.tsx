// Stand-in for the CodeMirror editor, which jsdom can't lay out. In a test file:
//   vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));
// It's a plain textarea labelled with the file name.
export function CodeEditor({
  value,
  onChange,
  label,
}: {
  value: string;
  onChange: (value: string) => void;
  label: string;
  language?: "json" | "markdown" | "code";
  className?: string;
}) {
  return (
    <textarea aria-label={label} defaultValue={value} onChange={(e) => onChange(e.target.value)} />
  );
}
