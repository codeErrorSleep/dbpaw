import { jdbcApi } from "@/services/api/jdbc";
import type { ConnectionForm } from "@/services/api";
import type { JdbcProfile } from "@/services/types/jdbc";

// Each preset selection owns a fresh ID. Never replace an existing profile.
export async function withJdbcProfile<T>(
  form: ConnectionForm,
  profile: JdbcProfile | null,
  mode: "test" | "create",
  action: () => Promise<T>,
): Promise<T> {
  if (!profile) return action();
  const id = form.host!;
  await jdbcApi.jdbc.save(id, profile, false);
  let keep = false;
  try {
    const result = await action();
    keep = mode === "create";
    return result;
  } finally {
    if (!keep) await jdbcApi.jdbc.remove(id);
  }
}
