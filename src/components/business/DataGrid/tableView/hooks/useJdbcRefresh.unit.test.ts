import "../../../../../../test-setup";
import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, renderHook } from "@testing-library/react";
import { invalidateJdbcTables } from "@/lib/jdbc-refresh";
import { jdbcApi } from "@/services/api/jdbc";
import { useJdbcRefresh } from "./useJdbcRefresh";

const live = { revision: "2", autoCommit: false, pending: false, timeoutSeconds: 0, busy: false, lost: false };

afterEach(() => {
  cleanup();
  mock.restore();
});

test("rollback while unmounted waits for drafts to clear", async () => {
  spyOn(jdbcApi.jdbc, "session").mockResolvedValue(live);
  const rows = [{ id: 1 }];
  const refresh = mock(async () => {});
  const useGrid = (editing: boolean) => useJdbcRefresh(10, rows, editing, refresh);
  renderHook(useGrid, { initialProps: false }).unmount();
  invalidateJdbcTables(10);
  const view = renderHook(useGrid, { initialProps: true });
  expect(refresh).not.toHaveBeenCalled();
  await act(async () => view.rerender(false));
  expect(refresh).toHaveBeenCalledTimes(1);
});

test("rollback and disconnect hides stale rows until explicit reconnect", async () => {
  const status = spyOn(jdbcApi.jdbc, "session").mockResolvedValue(null);
  const rows = [{ id: 2 }];
  const refresh = mock(async () => {});
  const view = renderHook(() => useJdbcRefresh(11, rows, false, refresh));
  await act(async () => invalidateJdbcTables(11));
  expect(view.result.current).toBe(true);
  expect(refresh).not.toHaveBeenCalled();
  status.mockResolvedValue(live);
  await act(async () => { window.dispatchEvent(new Event("dbpaw:jdbc-session-changed")); });
  expect(view.result.current).toBe(false);
  expect(refresh).toHaveBeenCalledTimes(1);
});
