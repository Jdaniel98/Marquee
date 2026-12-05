/**
 * Language tags as they appear in files and addons (`eng`, `en`, `pt-BR`,
 * `pob`) turned into names people read ("English", "Portuguese (Brazil)").
 */

/** ISO 639-2 (bibliographic and terminology) to 639-1, for common languages. */
const TWO_LETTER: Record<string, string> = {
  eng: "en", fre: "fr", fra: "fr", ger: "de", deu: "de", spa: "es", ita: "it", por: "pt",
  dut: "nl", nld: "nl", swe: "sv", nor: "no", nob: "nb", nno: "nn", dan: "da", fin: "fi",
  ice: "is", isl: "is", pol: "pl", cze: "cs", ces: "cs", slo: "sk", slk: "sk", slv: "sl",
  hun: "hu", rum: "ro", ron: "ro", bul: "bg", gre: "el", ell: "el", tur: "tr", rus: "ru",
  ukr: "uk", srp: "sr", hrv: "hr", bos: "bs", mac: "mk", mkd: "mk", alb: "sq", sqi: "sq",
  lit: "lt", lav: "lv", est: "et", ara: "ar", heb: "he", per: "fa", fas: "fa", urd: "ur",
  hin: "hi", ben: "bn", tam: "ta", tel: "te", mal: "ml", kan: "kn", mar: "mr", pan: "pa",
  guj: "gu", tha: "th", vie: "vi", ind: "id", may: "ms", msa: "ms", fil: "fil", tgl: "tl",
  chi: "zh", zho: "zh", jpn: "ja", kor: "ko", swa: "sw", amh: "am", yor: "yo", ibo: "ig",
  hau: "ha", zul: "zu", xho: "xh", afr: "af", aka: "ak", twi: "tw", ewe: "ee", som: "so",
  cat: "ca", baq: "eu", eus: "eu", glg: "gl", wel: "cy", cym: "cy", gle: "ga", geo: "ka",
  kat: "ka", arm: "hy", hye: "hy", aze: "az", kaz: "kk", uzb: "uz", mon: "mn", nep: "ne",
  sin: "si", khm: "km", lao: "lo", bur: "my", mya: "my",
  // OpenSubtitles' own codes.
  pob: "pt-BR", zht: "zh-Hant", zhe: "zh",
};

const names = (() => {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" });
  } catch {
    return null;
  }
})();

/** A BCP 47 tag for `raw`, or null when it isn't a language (`und`, `mis`). */
export function normaliseLang(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const tag = raw.trim().replace("_", "-");
  const [base, ...rest] = tag.split("-");
  const lower = base.toLowerCase();
  if (!/^[a-z]{2,3}$/.test(lower) || ["und", "mis", "mul", "zxx"].includes(lower)) return null;
  const two = TWO_LETTER[lower] ?? lower;
  return rest.length ? `${two}-${rest.join("-")}` : two;
}

/** Just the language part, for matching preferences: `pt-BR` → `pt`. */
export function baseLang(raw: string | null | undefined): string | null {
  return normaliseLang(raw)?.split("-")[0] ?? null;
}

export function languageName(raw: string | null | undefined): string {
  const tag = normaliseLang(raw);
  if (!tag) return raw?.trim() || "Unknown language";
  try {
    const name = names?.of(tag);
    if (name && name.toLowerCase() !== tag.toLowerCase()) return name;
  } catch {
    // Not a tag Intl knows.
  }
  return raw!.trim();
}

/** Languages offered in Settings, most common first after English. */
export const COMMON_LANGUAGES = [
  "en", "fr", "es", "pt", "de", "it", "nl", "ar", "zh", "ja", "ko", "hi", "ru", "tr", "pl", "sv",
  "da", "no", "fi", "el", "he", "id", "th", "vi", "uk", "cs", "ro", "hu", "sw", "yo", "ha", "ig",
  "ak", "ee", "zu", "af", "am",
];
