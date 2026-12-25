import { useEffect, useState } from "react";
import { z } from "zod";
import { get, RequestError } from "./api/client.ts";
import { initialLanguage, languages, storeLanguage, translate, type Language, type MessageKey } from "./i18n/index.ts";

type View = { kind: "loading" } | { kind: "empty" } | { kind: "failure"; error: RequestError };

export function App({ token }: { token: string }) {
  const [language, setLanguage] = useState<Language>(initialLanguage);
  const [view, setView] = useState<View>({ kind: "loading" });
  const t = (key: MessageKey, values?: Record<string, string>) => translate(language, key, values);

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  useEffect(() => {
    const abort = new AbortController();
    // The server has no recordings yet, so every readable answer is an error.
    get(token, "recording", z.never(), abort.signal).catch((error: unknown) => {
      if (abort.signal.aborted) return;
      if (!(error instanceof RequestError)) throw error;
      setView(error.code === "no_recording" ? { kind: "empty" } : { kind: "failure", error });
    });
    return () => {
      abort.abort();
    };
  }, [token]);

  return (
    <>
      <header className="flex min-h-[46px] items-center gap-3 bg-raised px-5 py-[7px]">
        <span className="text-base font-bold">{t("app.name")}</span>
        <select
          aria-label={t("language.label")}
          className="ml-auto h-[30px] border border-edge bg-ground px-2 text-[13px] hover:border-ink"
          value={language}
          onChange={(event) => {
            const chosen = languages.find(({ code }) => code === event.target.value)?.code ?? "en";
            storeLanguage(chosen);
            setLanguage(chosen);
          }}
        >
          {languages.map(({ code, name }) => (
            <option key={code} value={code} lang={code}>
              {name}
            </option>
          ))}
        </select>
      </header>
      <main className="px-5 pt-[74px] pb-10 md:pl-[150px]" aria-busy={view.kind === "loading"}>
        {view.kind === "loading" && <p role="status">{t("loading")}</p>}
        {view.kind === "empty" && <Statement title={t("empty.title")} body={t("empty.body")} />}
        {view.kind === "failure" && (
          <Statement title={t("failure.title")} body={t(view.error.messageKey, view.error.details)} />
        )}
      </main>
    </>
  );
}

function Statement({ title, body }: { title: string; body: string }) {
  return (
    <>
      <h1 className="max-w-[900px] text-[30px] leading-[38px] font-bold">{title}</h1>
      <p className="mt-2 max-w-[720px] text-[15px] leading-[23px]">{body}</p>
    </>
  );
}
