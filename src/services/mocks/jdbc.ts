import { COMMANDS } from "../commands";
import type {
  JdbcInventory,
  JdbcProfile,
  JdbcProgressSink,
} from "../types/jdbc";

const jars = new Map<string, string>();
const data: JdbcInventory = {
  profiles: [],
  cache: [],
  invalid: [],
  java: null,
  managed: false,
};

async function transfer(progress?: JdbcProgressSink) {
  if (!progress) return;
  progress.onmessage({
    phase: "download",
    attempt: 1,
    received: 512,
    total: 1024,
  });
  await new Promise((resolve) => setTimeout(resolve, 400));
  progress.onmessage({ phase: "verify", attempt: 1, received: 0, total: null });
}

export function handleJdbc(
  cmd: string,
  args: {
    id?: string;
    profile?: JdbcProfile;
    replace?: boolean;
    coordinate?: string;
    progress?: JdbcProgressSink;
  } = {},
) {
  const { id, profile, coordinate } = args;
  switch (cmd) {
    case COMMANDS.JDBC_INVENTORY:
      return Promise.resolve({
        ...structuredClone(data),
        cache: coordinate
          ? []
          : [...jars.keys()]
              .sort()
              .map((key) => ({ coordinate: key, bytes: 1048576 })),
        cachedJar: jars.get(coordinate ?? "") ?? null,
      });
    case COMMANDS.JDBC_INSTALL_RUNTIME:
      return transfer(args.progress).then(() => {
        data.java = "21.0.10";
        data.managed = true;
      });
    case COMMANDS.JDBC_DOWNLOAD: {
      if (!coordinate) return Promise.reject(new Error("Missing coordinate"));
      const jar = "maven/" + coordinate.split(":").join("-") + ".jar";
      if (jars.has(coordinate)) return Promise.resolve(jars.get(coordinate));
      return transfer(args.progress).then(() => {
        jars.set(coordinate, jar);
        return jar;
      });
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
