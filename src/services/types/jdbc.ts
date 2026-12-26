export interface JdbcProfile {
  class: string;
  url: string;
  jars: string[];
}
export interface JdbcEntry {
  id: string;
  profile: JdbcProfile;
  ready: boolean;
}
export interface JdbcInventory {
  cachedJar?: string | null;
  profiles: JdbcEntry[];
  invalid: string[];
  java: string | null;
  managed: boolean;
}
