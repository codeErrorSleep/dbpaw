import {
  central,
  normalizeMirror,
} from "@/lib/connection-form/jdbc-properties";
import { COMMANDS } from "../commands";
import type {
  JdbcSession,
  JdbcSessionAction,
  JdbcInventory,
  JdbcProfile,
  JdbcProgressSink,
} from "../types/jdbc";

const timeouts = new Map<string, number>();
const sessions = new Map<string, JdbcSession>();
let revision = 0;
export function advanceJdbcRevision(id: number) {
  const session = sessions.get(String(id));
  if (session) sessions.set(String(id), { ...session, pending: !session.autoCommit, revision: String(++revision) });
}

const repositories = new Map<string, Map<string, string>>();
const data: JdbcInventory = {
  mirror: central,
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
    id?: string | number;
    action?: JdbcSessionAction;
    profile?: JdbcProfile;
    replace?: boolean;
    coordinate?: string;
    mirror?: string;
    url?: string;
    progress?: JdbcProgressSink;
  } = {},
) {
  const { profile, coordinate, action } = args;
  const id = args.id?.toString();
  const jars = repositories.get(data.mirror) ?? new Map<string, string>();
  repositories.set(data.mirror, jars);
  switch (cmd) {
    case COMMANDS.JDBC_SESSION: {
      if (!id || !action) return Promise.reject(new Error("Missing JDBC action"));
      let state = sessions.get(id);
      if (action.kind === "connect" && !state) {
        state = { revision: String(++revision), autoCommit: true, timeoutSeconds: timeouts.get(id) ?? 0, pending: false, busy: false, lost: false };
      }
      if ("revision" in action) {
        if (!state || state.revision !== action.revision)
          return Promise.reject(new Error("Session changed"));
        state = { ...state, revision: String(++revision) };
        if (action.kind === "manual") state.autoCommit = false;
        if (action.kind === "auto") state.autoCommit = true;
        if (action.kind === "timeout") {
          state.timeoutSeconds = action.seconds;
          timeouts.set(id,action.seconds);
        } else state.pending = false;
      }
      if (state) sessions.set(id, state);
      return Promise.resolve(state ?? null);
    }
    case COMMANDS.JDBC_PREPARE_UPDATE:
      if ([...sessions.values()].some((s) => s.pending))
        return Promise.reject(new Error("Uncommitted changes"));
      return Promise.resolve();
    case COMMANDS.JDBC_DISCONNECT:
      if (id && sessions.get(id)?.pending) return Promise.reject(new Error("Uncommitted changes"));
      if (id) sessions.delete(id);
      return Promise.resolve();
    case COMMANDS.JDBC_APPLY_EDITS:
      if (id) advanceJdbcRevision(Number(id));
      return Promise.resolve();
    case COMMANDS.JDBC_SET_MIRROR: {
      const url = normalizeMirror(args.url ?? "");
      if (!url) return Promise.reject(new Error("Invalid mirror"));
      data.mirror = url;
      return Promise.resolve();
    }
    case COMMANDS.JDBC_INVENTORY:
      return Promise.resolve({
        ...structuredClone(data),
        cache: coordinate
          ? []
          : [...jars.keys()]
              .sort()
              .map((key) => ({
                coordinate: key,
                jar: jars.get(key)!,
                bytes: 1048576,
              })),
        cachedJar: jars.get(coordinate ?? "") ?? null,
      });
    case COMMANDS.JDBC_INSTALL_RUNTIME:
      return transfer(args.progress).then(() => {
        data.java = "21.0.10";
        data.managed = true;
      });
    case COMMANDS.JDBC_UNINSTALL: {
      const jar = coordinate && jars.get(coordinate);
      if (
        !jar ||
        args.mirror !== data.mirror ||
        data.profiles.some((p) => p.profile.jars.includes(jar))
      )
        return Promise.reject(new Error("Driver unavailable or in use"));
      jars.delete(coordinate);
      return Promise.resolve();
    }
    case COMMANDS.JDBC_DOWNLOAD: {
      if (!coordinate) return Promise.reject(new Error("Missing coordinate"));
      const [group, artifact, version] = coordinate.split(":");
      const jar =
        (data.mirror === central
          ? "maven/"
          : "mirrors/" + encodeURIComponent(data.mirror) + "/") +
        [
          group.split(".").join("/"),
          artifact,
          version,
          artifact + "-" + version + ".jar",
        ].join("/");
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
