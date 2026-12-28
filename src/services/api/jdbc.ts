import { invoke, progressChannel } from "./core";
import { COMMANDS } from "../commands";
import type { JdbcProfile, JdbcProgress } from "../types/jdbc";

type Listener = (progress: JdbcProgress) => void;

export const jdbcApi = {
  jdbc: {
    applyEdits: (args: import("../types/jdbc").JdbcEditRequest) =>
      invoke(COMMANDS.JDBC_APPLY_EDITS, args),
    inventory: (coordinate?: string) =>
      invoke(COMMANDS.JDBC_INVENTORY, { coordinate }),
    save: (id: string, profile: JdbcProfile, replace: boolean) =>
      invoke(COMMANDS.JDBC_SAVE_PROFILE, { id, profile, replace }),
    remove: (id: string) => invoke(COMMANDS.JDBC_REMOVE_PROFILE, { id }),
    setMirror: (url: string) => invoke(COMMANDS.JDBC_SET_MIRROR, { url }),
    session: (id: number, action: import("../types/jdbc").JdbcSessionAction) =>
      invoke(COMMANDS.JDBC_SESSION, { id, action }),
    prepareUpdate: (restart: boolean) => invoke(COMMANDS.JDBC_PREPARE_UPDATE, { restart }),
    disconnect: (id: number) => invoke(COMMANDS.JDBC_DISCONNECT, { id }),
    uninstall: (coordinate: string, mirror: string) =>
      invoke(COMMANDS.JDBC_UNINSTALL, { coordinate, mirror }),
    download: (coordinate: string, listener?: Listener) =>
      invoke(COMMANDS.JDBC_DOWNLOAD, {
        coordinate,
        progress: progressChannel(listener),
      }),
    install: (listener?: Listener) =>
      invoke(COMMANDS.JDBC_INSTALL_RUNTIME, {
        progress: progressChannel(listener),
      }),
  },
};
