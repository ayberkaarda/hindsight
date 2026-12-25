import { useEffect, useRef } from "react";
import { useText, type MessageKey } from "../i18n/index.ts";
import { useDebugger } from "./context.ts";

const groups: readonly { title: MessageKey; keys: readonly (readonly [string, MessageKey])[] }[] = [
  {
    title: "keys.back",
    keys: [
      ["Shift+F5", "keys.runBack"],
      ["Shift+F10", "keys.lineBack"],
      ["Shift+F11", "keys.intoBack"],
      ["Ctrl+Shift+F11", "keys.outBack"],
      [",", "keys.tickBack"],
      ["Home", "keys.start"],
    ],
  },
  {
    title: "keys.forward",
    keys: [
      ["F5", "keys.run"],
      ["F10", "keys.line"],
      ["F11", "keys.into"],
      ["Ctrl+F11", "keys.out"],
      [".", "keys.tick"],
      ["End", "keys.end"],
    ],
  },
  {
    title: "keys.askAndLook",
    keys: [
      ["W", "keys.w"],
      ["Alt+Left Alt+Right", "keys.jumps"],
      ["Esc", "keys.escape"],
      ["F9", "keys.breakpoint"],
      ["G", "keys.goto"],
      ["M", "keys.memory"],
      ["I", "keys.internals"],
      ["?", "keys.keys"],
    ],
  },
];

export function Keys() {
  const { t } = useText();
  const debug = useDebugger();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const close = () => {
    debug.showKeys(false);
  };
  const named = (keys: string) =>
    keys.replace(/Left|Right|Home|End/g, (key) =>
      t(({ Left: "key.left", Right: "key.right", Home: "key.home", End: "key.end" } as const)[key] ?? "key.end"),
    );
  return (
    <dialog
      ref={dialog}
      aria-labelledby="keys-title"
      className="m-auto w-[min(1120px,calc(100vw-32px))] max-w-none border border-edge bg-raised p-0 text-ink backdrop:bg-ground/80"
      onClose={close}
      onKeyDown={(event) => {
        if (event.key === "?") dialog.current?.close();
      }}
      onClick={(event) => {
        if (event.target === dialog.current) dialog.current.close();
      }}
    >
      <div className="px-5 pt-4 pb-5">
        <div className="flex items-center justify-between">
          <h1 id="keys-title" className="text-title font-bold">
            {t("tool.keys")}
          </h1>
          <button
            type="button"
            className="button"
            onClick={() => {
              dialog.current?.close();
            }}
          >
            {t("tool.close")}
            <KeyName>Esc</KeyName>
          </button>
        </div>
        <div className="mt-3 grid grid-cols-3 gap-x-9 gap-y-5 narrow:grid-cols-1">
          {groups.map(({ title, keys }) => (
            <section key={title}>
              <h2 className="pb-1">{t(title)}</h2>
              <dl className="text-small">
                {keys.map(([key, text]) => (
                  <div key={key} className="grid grid-cols-[132px_minmax(0,1fr)] gap-3 border-t border-rule py-1">
                    <dt>
                      {named(key)
                        .split(" ")
                        .map((part) => (
                          <KeyName key={part}>{part}</KeyName>
                        ))}
                    </dt>
                    <dd className="text-quiet">{t(text)}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
        <p className="mt-4 text-small text-quiet">{t("keys.breakpointNote")}</p>
      </div>
    </dialog>
  );
}

const KeyName = ({ children }: { children: string }) => <kbd className="block">{children}</kbd>;
