import en from "./en.json";
import tr from "./tr.json";

export type MessageKey = keyof typeof en;
export type Language = "en" | "tr";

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

/** Looks up a text and replaces each `{name}` with its value. */
export function translate(language: Language, key: MessageKey, values: Record<string, string> = {}): string {
  return messages[language][key].replace(/\{(\w+)\}/g, (whole, name: string) => values[name] ?? whole);
}
