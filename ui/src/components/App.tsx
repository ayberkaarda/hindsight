import { useEffect, useMemo, useState } from "react";
import { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import { Debugger } from "../debugger/debugger.ts";
import { initialLanguage, storeLanguage, TextContext, textIn, type Language } from "../i18n/index.ts";
import { DebuggerContext } from "./context.ts";
import { LanguageContext } from "./PageHeader.tsx";
import { Screen } from "./Screen.tsx";
import { Empty, Failure, Loading } from "./Statements.tsx";

type Opened = { kind: "loading" } | { kind: "failure"; error: RequestError } | { kind: "ready"; debug: Debugger };

export function App({ reader }: { reader: Reader }) {
  const [language, setLanguage] = useState<Language>(initialLanguage);
  const [opened, setOpened] = useState<Opened>({ kind: "loading" });
  const text = useMemo(() => textIn(language), [language]);
  const choose = useMemo(
    () => (chosen: Language) => {
      storeLanguage(chosen);
      setLanguage(chosen);
    },
    [],
  );

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  useEffect(() => {
    const abort = new AbortController();
    reader.overview(abort.signal).then(
      (overview) => {
        const debug = new Debugger(reader, overview);
        debug.start();
        setOpened({ kind: "ready", debug });
      },
      (error: unknown) => {
        if (abort.signal.aborted) return;
        if (!(error instanceof RequestError)) throw error;
        setOpened({ kind: "failure", error });
      },
    );
    return () => {
      abort.abort();
    };
  }, [reader]);

  return (
    <TextContext value={text}>
      <LanguageContext value={choose}>
        {opened.kind === "loading" && <Loading />}
        {opened.kind === "failure" &&
          (opened.error.code === "no_recording" ? <Empty /> : <Failure error={opened.error} />)}
        {opened.kind === "ready" && (
          <DebuggerContext value={opened.debug}>
            <Screen />
          </DebuggerContext>
        )}
      </LanguageContext>
    </TextContext>
  );
}
