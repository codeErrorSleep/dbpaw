// Values can contain '=' and spaces. Split only on the first delimiter.
export function parseJdbcProperties(text = "") {
  const entries: [string, string][] = [];
  const keys = new Set<string>();
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const delimiter = line.indexOf("=");
    if (delimiter <= 0) return null;
    const key = line.slice(0, delimiter).trim();
    const value = line.slice(delimiter + 1);
    const lower = key.toLowerCase();
    const compact = lower.replace(/[_.-]/g, "");
    if (
      entries.length >= 64 ||
      !/^[a-zA-Z0-9_.-]{1,128}$/.test(key) ||
      keys.has(lower) ||
      /^(user|username|uid|pass|apikey|privatekey|constructor|proto|prototype)$/.test(
        compact,
      ) ||
      /password|passwd|pwd|token|secret|credential/.test(compact) ||
      /[\r\0]/.test(value) ||
      new TextEncoder().encode(value).length > 4096
    )
      return null;
    keys.add(lower);
    entries.push([key, value]);
  }
  return entries.length ? { properties: Object.fromEntries(entries) } : {};
}

export const central = "https://repo.maven.apache.org/maven2/";

export function normalizeMirror(input: string) {
  const value = input.trim();
  if (!value) return central;
  if (
    !value.startsWith("https://") ||
    /[\\?#@\s]/.test(value) ||
    value.length > 2048
  )
    return null;
  try {
    const url = new URL(value);
    const base = url.href.replace(/\/+$/, "") + "/";
    return base.length > 2048 || (base !== central && base.startsWith(central))
      ? null
      : base;
  } catch {
    return null;
  }
}
