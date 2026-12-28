export type JdbcSessionAction =
  | { kind: "status" | "connect" }
  | { kind: "manual" | "auto" | "commit" | "rollback"; revision: string }
  | { kind: "timeout"; revision: string; seconds: number };

export interface JdbcSession {
  revision: string;
  autoCommit: boolean;
  timeoutSeconds: number;
  busy: boolean;
  pending: boolean;
  lost: boolean;
}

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
  cache: { coordinate: string; jar: string; bytes: number }[];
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

export type JdbcEdit = {
  op: "insert" | "update" | "delete";
  keys: Record<string, string>;
  values: Record<string, string | null>;
};

export type JdbcEditRequest = {
  id: number;
  schema: string;
  table: string;
  edits: JdbcEdit[];
};
