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
};
export type DialogForm = ConnectionForm & { jdbcSetup?: JdbcSetup };

export function newJdbcSetup(preset: JdbcPreset): JdbcSetup {
  const match = preset.url.match(
    /\/\/localhost:(\d+)(?:\/|;databaseName=)([^;]+)/,
  );
  return {
    preset,
    host: match ? "localhost" : "",
    port: match?.[1] ?? "",
    database: match?.[2] ?? preset.url.slice("jdbc:h2:mem:".length),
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
  if (!/^[\p{L}\p{N}_$-][\p{L}\p{N}_. $-]*$/u.test(db)) return null;
  if (preset.url.startsWith("jdbc:h2:mem:")) return "jdbc:h2:mem:" + db;
  const address = safeHost(host);
  if (
    !address ||
    !/^\d{1,5}$/.test(port) ||
    Number(port) < 1 ||
    Number(port) > 65535
  )
    return null;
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
  return url && setup.jar
    ? { url, class: setup.preset.driver, jars: [setup.jar] }
    : null;
}
