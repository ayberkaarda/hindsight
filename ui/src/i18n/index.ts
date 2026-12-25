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

/** Texts and numbers in one language. */
export interface Text {
  language: Language;
  /** Looks up a text and replaces each `{name}` with its value. Numbers get separators. */
  t: (key: MessageKey, values?: Values) => string;
  number: (value: number, options?: Intl.NumberFormatOptions) => string;
}

export function textIn(language: Language): Text {
  const plain = new Intl.NumberFormat(language);
  const number: Text["number"] = (value, options) =>
    options ? new Intl.NumberFormat(language, options).format(value) : plain.format(value);
  const t: Text["t"] = (key, values = {}) =>
    messages[language][key].replace(/\{(\w+)\}/g, (whole, name: string) => {
      const value = values[name];
      if (value === undefined) return whole;
      return typeof value === "number" ? number(value) : value;
    });
  return { language, t, number };
}

/** Turkish has one form after a number, English needs a second one for 1. */
export const plural = (count: number, one: MessageKey, many: MessageKey): MessageKey => (count === 1 ? one : many);

export const TextContext = createContext<Text>(textIn("en"));
export const useText = (): Text => useContext(TextContext);
