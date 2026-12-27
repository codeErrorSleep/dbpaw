import { invoke } from "./core";
import { COMMANDS } from "../commands";
import type { JdbcProfile } from "../types/jdbc";

export const jdbcApi = {
  jdbc: {
    inventory: (coordinate?: string) =>
      invoke(COMMANDS.JDBC_INVENTORY, { coordinate }),
    save: (id: string, profile: JdbcProfile, replace: boolean) =>
      invoke(COMMANDS.JDBC_SAVE_PROFILE, { id, profile, replace }),
    remove: (id: string) => invoke(COMMANDS.JDBC_REMOVE_PROFILE, { id }),
    download: (coordinate: string) =>
      invoke(COMMANDS.JDBC_DOWNLOAD, { coordinate }),
    install: () => invoke(COMMANDS.JDBC_INSTALL_RUNTIME, {}),
  },
};
