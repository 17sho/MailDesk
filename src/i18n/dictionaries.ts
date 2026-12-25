// Auto-generated locale loader & types for MailDesk 8-language i18n engine
// Tuple order reference: [zh-TW, en, ja, ko, ru, es, fr] (source key = zh-CN)

export type LocaleTuple7 = readonly [
  zhTW: string,
  en: string,
  ja: string,
  ko: string,
  ru: string,
  es: string,
  fr: string,
];

export type NonZhCnLocale =
  | "zh-TW"
  | "en"
  | "ja"
  | "ko"
  | "ru"
  | "es"
  | "fr";

export interface SingleLocaleBundle {
  EXACT_DICT: Record<string, string>;
  TEMPLATE_DICT: Record<string, string>;
  JSX_COMPOSITE_DICT: Record<string, string>;
}

export function loadLocaleBundle(
  locale: NonZhCnLocale,
): Promise<SingleLocaleBundle> {
  switch (locale) {
    case "zh-TW":
      return import("./locales/zh-TW");
    case "en":
      return import("./locales/en");
    case "ja":
      return import("./locales/ja");
    case "ko":
      return import("./locales/ko");
    case "ru":
      return import("./locales/ru");
    case "es":
      return import("./locales/es");
    case "fr":
      return import("./locales/fr");
  }
}
