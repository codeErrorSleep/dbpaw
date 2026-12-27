import { invoke, progressChannel } from "./core";
import { COMMANDS } from "../commands";
import type { JdbcProfile, JdbcProgress } from "../types/jdbc";

type Listener = (progress: JdbcProgress) => void;

export const jdbcApi = {
  jdbc: {
    inventory: (coordinate?: string) =>
      invoke(COMMANDS.JDBC_INVENTORY, { coordinate }),
    save: (id: string, profile: JdbcProfile, replace: boolean) =>
      invoke(COMMANDS.JDBC_SAVE_PROFILE, { id, profile, replace }),
    remove: (id: string) => invoke(COMMANDS.JDBC_REMOVE_PROFILE, { id }),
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
