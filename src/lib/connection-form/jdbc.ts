import { parseJdbcProperties } from "./jdbc-properties";
import presets from "@/lib/jdbc-presets.json";
import type { ConnectionForm } from "@/services/api";
import type { JdbcProfile } from "@/services/types/jdbc";

export const jdbcChoices = presets.filter((p) => p.coordinate);
export type JdbcPreset = (typeof jdbcChoices)[number];
export type JdbcSetup = {
  preset: JdbcPreset;
  host: string;
  port: string;
  database: string;
  jar?: string;
  propertyText?: string;
};
export type DialogForm = ConnectionForm & { jdbcSetup?: JdbcSetup };

export function jdbcPresetLabel(
  name: string,
  translate: (key: string) => string,
) {
  return ["custom", "Dameng", "KingbaseES"].includes(name)
    ? translate("connection.dialog.jdbc." + name)
    : name;
}

export function newJdbcSetup(preset: JdbcPreset): JdbcSetup {
  const match = preset.url.match(
    /\/\/localhost:(\d+)(?:(?:\/|;databaseName=)([^;]+))?/,
  );
  return {
    preset,
    host: match ? "localhost" : "",
    port: match?.[1] ?? "",
    database: match
      ? (match[2] ?? "")
      : preset.url.slice("jdbc:h2:mem:".length),
  };
}

function safeHost(value: string) {
  const host = value.trim();
  if (/^[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*$/.test(host)) return host;
  if (!host.includes(":")) return null;
  const ipv6 = host.startsWith("[") ? host : "[" + host + "]";
  if (!/^\[[0-9a-f:.]+\]$/i.test(ipv6)) return null;
  try {
    return new URL("http://" + ipv6).hostname;
  } catch {
    return null;
  }
}

// Only substitute identifiers. JDBC URL properties belong in the advanced manager.
export function jdbcUrl({ preset, host, port, database }: JdbcSetup) {
  const db = database.trim();
  if (
    !(preset.name === "Dameng" && !db) &&
    !/^[\p{L}\p{N}_$-][\p{L}\p{N}_. $-]*$/u.test(db)
  )
    return null;
  if (preset.url.startsWith("jdbc:h2:mem:")) return "jdbc:h2:mem:" + db;
  const address = safeHost(host);
  if (
    !address ||
    !/^\d{1,5}$/.test(port) ||
    Number(port) < 1 ||
    Number(port) > 65535
  )
    return null;
  if (preset.name === "Dameng") {
    return (
      "jdbc:dm://" +
      address +
      ":" +
      Number(port) +
      (db ? "?schema=" + encodeURIComponent(db) : "")
    );
  }
  const url = preset.url.replace(
    /\/\/localhost:\d+(\/|;databaseName=)[^;]+/,
    (_, sep) => "//" + address + ":" + Number(port) + sep + db,
  );
  return url.includes("://" + address + ":") ||
    url.includes("@//" + address + ":")
    ? url
    : null;
}

export function jdbcProfile(setup: JdbcSetup): JdbcProfile | null {
  const url = jdbcUrl(setup);
  const extra = parseJdbcProperties(setup.propertyText);
  return url && setup.jar && extra
    ? { ...extra, url, class: setup.preset.driver, jars: [setup.jar] }
    : null;
}
