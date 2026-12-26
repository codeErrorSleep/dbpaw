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
  profiles: JdbcEntry[];
  invalid: string[];
  java: string | null;
  managed: boolean;
}
