import { useEffect, useRef } from "react";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { json } from "@codemirror/lang-json";
import {
  bracketMatching,
  HighlightStyle,
  indentOnInput,
  syntaxHighlighting,
} from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import {
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";

// Colours come from the design tokens.
const theme = EditorView.theme(
  {
    "&": {
      backgroundColor: "var(--bg)",
      color: "var(--fg)",
      fontSize: "12px",
      border: "1px solid var(--border)",
      borderRadius: "6px",
    },
    "&.cm-focused": { outline: "none", borderColor: "var(--border-strong)" },
    ".cm-scroller": {
      fontFamily: '"Geist Mono Variable", ui-monospace, monospace',
      lineHeight: "1.6",
    },
    ".cm-content": { caretColor: "var(--fg)", padding: "8px 0" },
    ".cm-gutters": {
      backgroundColor: "var(--bg)",
      color: "var(--fg-subtle)",
      border: "none",
      borderRight: "1px solid var(--border)",
    },
    ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "var(--bg-subtle)" },
    ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
      backgroundColor: "color-mix(in srgb, var(--accent) 35%, transparent) !important",
    },
    ".cm-matchingBracket": {
      backgroundColor: "var(--bg-hover)",
      outline: "1px solid var(--border-strong)",
    },
  },
  { dark: true },
);

const highlight = HighlightStyle.define([
  { tag: tags.propertyName, color: "var(--fg)" },
  { tag: tags.string, color: "var(--success)" },
  { tag: tags.number, color: "var(--warning)" },
  { tag: [tags.bool, tags.null], color: "var(--accent)" },
  { tag: tags.punctuation, color: "var(--fg-muted)" },
]);

/**
 * A code editor for JSON, or for Markdown as wrapped plain text. Uncontrolled
 * after mount: `value` sets the starting text.
 */
export function CodeEditor({
  value,
  onChange,
  label,
  language = "json",
  className,
}: {
  value: string;
  onChange: (value: string) => void;
  label: string;
  language?: "json" | "markdown" | "code";
  className?: string;
}) {
  const container = useRef<HTMLDivElement>(null);
  const onChangeRef = useRef(onChange);
  useEffect(() => {
    onChangeRef.current = onChange;
  }, [onChange]);

  // Created once; the parent remounts it (with a `key`) to load other text.
  const initial = useRef(value);
  useEffect(() => {
    if (!container.current) return;
    const view = new EditorView({
      parent: container.current,
      state: EditorState.create({
        doc: initial.current,
        extensions: [
          lineNumbers(),
          highlightActiveLineGutter(),
          highlightActiveLine(),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          language === "json" ? json() : language === "markdown" ? EditorView.lineWrapping : [],
          syntaxHighlighting(highlight),
          keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
          theme,
          EditorView.contentAttributes.of({ "aria-label": label }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) onChangeRef.current(update.state.doc.toString());
          }),
        ],
      }),
    });
    return () => view.destroy();
  }, [label, language]);

  return <div ref={container} className={className} />;
}
