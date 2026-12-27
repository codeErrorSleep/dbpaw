import { COMMANDS } from "../commands";
import type { JdbcInventory, JdbcProfile } from "../types/jdbc";

const jars = new Map<string, string>();
const data: JdbcInventory = {
  profiles: [],
  invalid: [],
  java: null,
  managed: false,
};

export function handleJdbc(
  cmd: string,
  args: {
    id?: string;
    profile?: JdbcProfile;
    replace?: boolean;
    coordinate?: string;
  } = {},
) {
  const { id, profile, coordinate } = args;
  switch (cmd) {
    case COMMANDS.JDBC_INVENTORY:
      return Promise.resolve({
        ...structuredClone(data),
        cachedJar: jars.get(coordinate ?? "") ?? null,
      });
    case COMMANDS.JDBC_INSTALL_RUNTIME:
      data.java = "21.0.10";
      data.managed = true;
      return Promise.resolve();
    case COMMANDS.JDBC_DOWNLOAD: {
      if (!coordinate) return Promise.reject(new Error("Missing coordinate"));
      const jar = "maven/" + coordinate.split(":").join("-") + ".jar";
      jars.set(coordinate, jar);
      return Promise.resolve(jar);
    }
    case COMMANDS.JDBC_SAVE_PROFILE:
      if (!id || !profile) return Promise.reject(new Error("Invalid profile"));
      if (!args.replace && data.profiles.some((p) => p.id === id))
        return Promise.reject(new Error("Profile already exists"));
      data.profiles = [
        ...data.profiles.filter((p) => p.id !== id),
        { id, profile, ready: true },
      ];
      return Promise.resolve();
    case COMMANDS.JDBC_REMOVE_PROFILE:
      data.profiles = data.profiles.filter((p) => p.id !== id);
      return Promise.resolve();
    default:
      return null;
  }
}
