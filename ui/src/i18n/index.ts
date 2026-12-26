import { createContext, useContext } from "react";
import en from "./en.json";
import tr from "./tr.json";

export type MessageKey = keyof typeof en;
export type Language = "en" | "tr";
export type Values = Record<string, string | number>;

const messages: Record<Language, Record<MessageKey, string>> = { en, tr };
const storageKey = "hindsight.language";

export const languages: readonly { code: Language; name: string }[] = [
  { code: "en", name: "English" },
  { code: "tr", name: "Türkçe" },
];

const isLanguage = (value: string | null): value is Language => value === "en" || value === "tr";

/** The stored choice, or else the first language of the browser that has a translation. */
export function initialLanguage(stored = localStorage.getItem(storageKey), preferred = navigator.languages): Language {
  if (isLanguage(stored)) return stored;
  return preferred.map((tag) => tag.slice(0, 2).toLowerCase()).find(isLanguage) ?? "en";
}

export function storeLanguage(language: Language): void {
  localStorage.setItem(storageKey, language);
}

export const isMessageKey = (key: string): key is MessageKey => Object.hasOwn(en, key);

const rightToLeft = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc\u{10800}-\u{10fff}\u{1e800}-\u{1efff}]/u;

/** Keeps letters that run from right to left from moving the words around them. */
const isolated = (value: string): string => (rightToLeft.test(value) ? `\u2068${value}\u2069` : value);

/** Texts and numbers in one language. */
export interface Text {
  language: Language;
  /**
   * Looks up a text and replaces each `{name}` with its value. Numbers get
   * separators. `{name:tick|ticks}` gives the first word for 1 and else the second.
   */
  t: (key: MessageKey, values?: Values) => string;
  number: (value: number, options?: Intl.NumberFormatOptions) => string;
}

export function textIn(language: Language): Text {
  const plain = new Intl.NumberFormat(language);
  const number: Text["number"] = (value, options) =>
    options ? new Intl.NumberFormat(language, options).format(value) : plain.format(value);
  const t: Text["t"] = (key, values = {}) =>
    messages[language][key].replace(
      /\{(\w+)(?::([^|}]*)\|([^}]*))?\}/g,
      (whole, name: string, one: string | undefined, many: string | undefined) => {
        const value = values[name];
        if (value === undefined) return whole;
        if (one !== undefined && many !== undefined) return String(value) === "1" ? one : many;
        return typeof value === "number" ? number(value) : isolated(value);
      },
    );
  return { language, t, number };
}

export const TextContext = createContext<Text>(textIn("en"));
export const useText = (): Text => useContext(TextContext);
