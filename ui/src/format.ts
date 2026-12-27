/** An address with eight digits, as in `0x00080910`. */
export const hex = (value: number, digits = 8): string => `0x${value.toString(16).padStart(digits, "0")}`;

export const hexByte = (byte: number): string => byte.toString(16).padStart(2, "0");

export const hexBytes = (bytes: readonly number[]): string => bytes.map(hexByte).join(" ");

/** The server sends bytes as two digits each without spaces. */
export const parseBytes = (text: string): number[] =>
  Array.from({ length: text.length / 2 }, (_, index) => Number.parseInt(text.slice(index * 2, index * 2 + 2), 16));

export const isPrintable = (byte: number): boolean => byte > 31 && byte < 127;

export const letters = (bytes: readonly number[]): string =>
  bytes.map((byte) => (isPrintable(byte) ? String.fromCharCode(byte) : "·")).join("");

/** A little-endian number without a sign. */
export const littleEndian = (bytes: readonly number[]): bigint =>
  bytes.reduceRight((sum, byte) => (sum << 8n) | BigInt(byte), 0n);

/** Reads a tick that a person typed, with any separators between the digits. */
export function parseTick(text: string, end: number): number | null {
  const digits = text.replace(/[\s.,]/g, "");
  if (!/^\d+$/.test(digits)) return null;
  const tick = Number(digits);
  return tick <= end ? tick : null;
}

/** Reads an address in hexadecimal digits, with or without `0x`. */
export function parseAddress(text: string, size: number): number | null {
  const digits = /^(?:0x)?([0-9a-f]+)$/i.exec(text.trim())?.[1];
  if (digits === undefined) return null;
  const address = Number.parseInt(digits, 16);
  return address < size ? address : null;
}

/**
 * A name or value of the program as the page may show it. Marks that turn the
 * direction of the text around could make one name look like another.
 */
export const readable = (text: string): string => text.replace(/[\p{Bidi_Control}\p{Cc}]/gu, "\ufffd");

/** The last part of a path. */
export const fileName = (path: string): string => readable(path.split(/[/\\]/).at(-1) ?? path);

/** A file as a command names it. Quotes are the same in PowerShell and in the shells of Linux. */
export function argument(path: string): string {
  if (/^[\p{L}\p{N}_./\\:+-]+$/u.test(path)) return path;
  // Between double quotes these characters would have a meaning.
  return /["$`!]/.test(path) ? `'${readable(path)}'` : `"${readable(path)}"`;
}
