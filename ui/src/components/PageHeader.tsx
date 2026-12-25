import { createContext, useContext } from "react";
import { languages, useText, type Language } from "../i18n/index.ts";

export const LanguageContext = createContext<(language: Language) => void>(() => undefined);

/** The header of the pages around the debugger. */
export function PageHeader() {
  const { t, language } = useText();
  const choose = useContext(LanguageContext);
  return (
    <header className="flex min-h-[46px] items-center bg-raised px-(--side) py-[7px]">
      <span className="text-[16px] leading-[22px] font-bold">{t("app.name")}</span>
      <select
        aria-label={t("language.label")}
        className="field ml-auto"
        value={language}
        onChange={(event) => {
          choose(languages.find(({ code }) => code === event.target.value)?.code ?? "en");
        }}
      >
        {languages.map(({ code, name }) => (
          <option key={code} value={code} lang={code}>
            {name}
          </option>
        ))}
      </select>
    </header>
  );
}
