import { cpp } from "@codemirror/lang-cpp";
import { rust } from "@codemirror/lang-rust";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState, RangeSetBuilder, Text, type Extension } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  GutterMarker,
  gutterLineClass,
  highlightSpecialChars,
  lineNumbers,
  WidgetType,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import type { SourceView } from "../bindings/SourceView.ts";

/** What changes while the text stays the same. */
export interface Marks {
  line: number | null;
  kind: "now" | "trap" | "outer";
  /** Text at the end of the current line */
  values: string;
  breakpoints: readonly number[];
}

export interface Editor {
  mark: (marks: Marks) => void;
  /** The line of the text cursor */
  caret: () => number;
  destroy: () => void;
}

const lineHeight = 19;

const look = EditorView.theme(
  {
    "&": { height: "100%", backgroundColor: "transparent", color: "var(--color-ink)", fontSize: "13px" },
    "&.cm-focused": { outline: "2px solid var(--color-now)", outlineOffset: "-2px" },
    ".cm-scroller": {
      fontFamily: "var(--font-mono)",
      fontVariantLigatures: "none",
      lineHeight: `${String(lineHeight)}px`,
      scrollbarColor: "var(--color-edge) var(--color-ground)",
      scrollbarWidth: "thin",
    },
    ".cm-content": { padding: "6px 0 40px", caretColor: "var(--color-ink)" },
    ".cm-line": { padding: "0 20px 0 14px" },
    ".cm-gutters": { backgroundColor: "var(--color-ground)", color: "var(--color-quiet)", border: "0" },
    ".cm-lineNumbers .cm-gutterElement": {
      position: "relative",
      minWidth: "50px",
      padding: "0 12px 0 10px",
      fontSize: "12px",
      cursor: "default",
    },
    ".cm-lineNumbers .code": { cursor: "pointer", color: "var(--color-ink)" },
    ".cm-lineNumbers .code:hover": { backgroundColor: "var(--color-rule)" },
    ".cm-lineNumbers .breakpoint": { isolation: "isolate", color: "var(--color-dark)", fontWeight: "700" },
    ".cm-lineNumbers .breakpoint::before": {
      content: "''",
      position: "absolute",
      inset: "0",
      zIndex: "-1",
      backgroundColor: "var(--color-ink)",
      clipPath: "polygon(8px 1px, calc(100% - 9px) 1px, calc(100% - 1px) 50%, calc(100% - 9px) calc(100% - 1px), 8px calc(100% - 1px))",
    },
    ".now": { backgroundColor: "var(--color-now-ground)" },
    ".trap": { backgroundColor: "var(--color-bad-ground)" },
    ".outer": { backgroundColor: "var(--color-hover)" },
    ".values": { marginLeft: "5ch", fontWeight: "700" },
  },
  { dark: true },
);

const colours = HighlightStyle.define([
  { tag: [tags.keyword, tags.typeName, tags.modifier, tags.controlKeyword], fontWeight: "700" },
  { tag: [tags.comment, tags.processingInstruction, tags.meta], color: "var(--color-quiet)" },
]);

class LineClass extends GutterMarker {
  constructor(override readonly elementClass: string) {
    super();
  }
  override eq(other: LineClass): boolean {
    return other.elementClass === this.elementClass;
  }
}

class Values extends WidgetType {
  constructor(private readonly text: string) {
    super();
  }
  override eq(other: Values): boolean {
    return other.text === this.text;
  }
  toDOM(): HTMLElement {
    const element = document.createElement("span");
    element.className = "values";
    element.textContent = this.text;
    return element;
  }
}

function language(path: string): Extension {
  if (/\.rs$/i.test(path)) return rust();
  return /\.(c|h|cc|cpp|cxx|hpp|hh)$/i.test(path) ? cpp() : [];
}

/** Gives lines a class in the gutter. */
function lineClass(doc: Text, lines: readonly number[], name: string): Extension {
  const mark = new LineClass(name);
  const builder = new RangeSetBuilder<GutterMarker>();
  const sorted = [...new Set(lines)].filter((line) => line >= 1 && line <= doc.lines).sort((a, b) => a - b);
  for (const line of sorted) {
    const { from } = doc.line(line);
    builder.add(from, from, mark);
  }
  return gutterLineClass.of(builder.finish());
}

/** Only what changes with a step. The lines with code can be many and stay the same. */
function marking(state: EditorState, { line, kind, values, breakpoints }: Marks): Extension {
  const extensions = [lineClass(state.doc, breakpoints, "breakpoint"), lineClass(state.doc, line === null ? [] : [line], kind)];
  if (line !== null && line >= 1 && line <= state.doc.lines) {
    const { from, to } = state.doc.line(line);
    const band = Decoration.line({ class: kind }).range(from);
    const end = Decoration.widget({ widget: new Values(values), side: 1 }).range(to);
    extensions.push(EditorView.decorations.of(Decoration.set(values === "" ? [band] : [band, end])));
  }
  return extensions;
}

/**
 * Shows a source file. It lives in a shadow root because the editor then adds
 * its styles as style sheets, which the security policy of the page allows,
 * and not as a style element.
 */
export function openEditor(host: HTMLElement, source: SourceView, label: string, onToggle: (line: number) => void): Editor {
  const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
  const marks = new Compartment();
  const parent = document.createElement("div");
  parent.style.height = "100%";
  root.replaceChildren(parent);
  const doc = Text.of(source.text.split(/\r\n?|\n/));
  const view = new EditorView({
    root,
    parent,
    state: EditorState.create({
      doc,
      extensions: [
        EditorState.readOnly.of(true),
        EditorView.contentAttributes.of({
          "aria-label": label,
          "aria-readonly": "true",
          tabindex: "0",
          // No keyboard on the screen of a phone, as nothing can be typed.
          inputmode: "none",
        }),
        lineNumbers({
          domEventHandlers: {
            mousedown: (_, block) => {
              onToggle(view.state.doc.lineAt(block.from).number);
              return true;
            },
          },
        }),
        lineClass(doc, source.code, "code"),
        // Shows marks for the direction of text, which could make code look like other code.
        highlightSpecialChars({
          addSpecialChars: /[\u202a-\u202c\u2068]/,
          render: () => {
            const mark = document.createElement("span");
            mark.textContent = "\ufffd";
            return mark;
          },
        }),
        language(source.path),
        syntaxHighlighting(colours),
        look,
        marks.of([]),
      ],
    }),
  });
  let shown: number | null = null;
  /** Scrolls only if the current line is near an edge or outside, so that steps do not make the text jump. */
  const reveal = () => {
    if (shown === null) return;
    const { from } = view.state.doc.line(shown);
    const { top } = view.lineBlockAt(from);
    const { scrollTop, clientHeight } = view.scrollDOM;
    if (top >= scrollTop + 2 * lineHeight && top + 4 * lineHeight <= scrollTop + clientHeight) return;
    view.dispatch({ effects: EditorView.scrollIntoView(from, { y: "start", yMargin: clientHeight * 0.3 }) });
  };
  const resized = new ResizeObserver(reveal);
  resized.observe(host);
  return {
    mark: (next) => {
      const { state } = view;
      view.dispatch({ effects: marks.reconfigure(marking(state, next)) });
      if (next.line === null || next.line === shown || next.line > state.doc.lines) return;
      shown = next.line;
      const { from } = state.doc.line(next.line);
      // The text cursor follows, so the key for a breakpoint means this line.
      if (!view.hasFocus) view.dispatch({ selection: { anchor: from } });
      reveal();
    },
    caret: () => view.state.doc.lineAt(view.state.selection.main.head).number,
    destroy: () => {
      resized.disconnect();
      view.destroy();
    },
  };
}
