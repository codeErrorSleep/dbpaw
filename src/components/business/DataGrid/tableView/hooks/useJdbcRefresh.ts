import { useEffect, useRef, useState } from "react";
import { markJdbcLoaded, needsJdbcRefresh } from "@/lib/jdbc-refresh";
import { jdbcApi } from "@/services/api/jdbc";

export function useJdbcRefresh(
  id: number | undefined,
  rows: object,
  editing: boolean,
  refresh: () => Promise<void>,
) {
  const latest = useRef(refresh);
  latest.current = refresh;
  const [blocked, setBlocked] = useState<object>();
  useEffect(() => {
    if (id == null) return;
    let ticket = 0;
    async function check(connection: number) {
      // Record the version even with a draft. Consume it only after editing.
      if (!needsJdbcRefresh(connection, rows) || editing) return;
      const current = ++ticket;
      const info = await jdbcApi.jdbc
        .session(connection, { kind: "status" })
        .catch(() => null);
      if (ticket !== current) return;
      // An explicit disconnect must not open a new session to refresh.
      if (!info || info.lost) {
        setBlocked(rows);
        return;
      }
      setBlocked(undefined);
      markJdbcLoaded(connection, rows);
      await latest.current();
    }
    const onChange = () => void check(id);
    onChange();
    window.addEventListener("dbpaw:jdbc-session-changed", onChange);
    return () => {
      ticket++;
      window.removeEventListener("dbpaw:jdbc-session-changed", onChange);
    };
  }, [id, rows, editing]);
  return blocked === rows && !editing;
}
