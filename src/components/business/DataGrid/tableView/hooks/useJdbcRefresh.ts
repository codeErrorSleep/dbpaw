import { useEffect, useRef } from "react";

export function useJdbcRefresh(
  id: number | undefined,
  editing: boolean,
  refresh: () => Promise<void>,
) {
  const latest = useRef(refresh);
  latest.current = refresh;
  useEffect(() => {
    if (id == null) return;
    // Preserve local drafts when a transaction ends in another tab.
    const onEnd = (event: Event) => {
      if ((event as CustomEvent<number>).detail === id && !editing) {
        void latest.current();
      }
    };
    window.addEventListener("dbpaw:jdbc-refresh", onEnd);
    return () => window.removeEventListener("dbpaw:jdbc-refresh", onEnd);
  }, [id, editing]);
}
