export interface JdbcProfile {
  class: string;
  url: string;
  jars: string[];
  properties?: Record<string, string>;
}
export interface JdbcEntry {
  id: string;
  profile: JdbcProfile;
  ready: boolean;
}
export interface JdbcInventory {
  mirror: string;
  cache: { coordinate: string; bytes: number }[];
  cachedJar?: string | null;
  profiles: JdbcEntry[];
  invalid: string[];
  java: string | null;
  managed: boolean;
}

export interface JdbcProgress {
  phase: "metadata" | "download" | "verify" | "unpack";
  attempt: number;
  received: number;
  total: number | null;
}

export type JdbcProgressSink = { onmessage: (event: JdbcProgress) => void };
