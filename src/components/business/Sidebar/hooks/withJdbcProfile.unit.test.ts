import { expect, mock, test } from "bun:test";
const save = mock(
  async (_id: string, _profile: unknown, _replace: boolean) => {},
);
const remove = mock(async (_id: string) => {});
mock.module("@/services/api/jdbc", () => ({
  jdbcApi: { jdbc: { save, remove } },
}));
import { withJdbcProfile } from "./withJdbcProfile";
const form = {
  driver: "jdbc" as const,
  host: "new_profile",
  password: "secret",
  name: "test",
};
const profile = {
  class: "org.h2.Driver",
  url: "jdbc:h2:mem:test",
  jars: ["h2.jar"],
};
test("remove ephemeral profiles, persist successful creations, and never remove a conflicting profile", async () => {
  await withJdbcProfile(form, profile, "test", async () => true);
  expect(save).toHaveBeenCalledWith("new_profile", profile, false);
  expect(remove).toHaveBeenCalledTimes(1);
  await withJdbcProfile(form, profile, "create", async () => true);
  expect(remove).toHaveBeenCalledTimes(1);
  await expect(
    withJdbcProfile(form, profile, "create", async () => {
      throw new Error("create failed");
    }),
  ).rejects.toThrow("create failed");
  expect(remove).toHaveBeenCalledTimes(2);
  save.mockRejectedValueOnce(new Error("collision"));
  await expect(
    withJdbcProfile(form, profile, "test", async () => true),
  ).rejects.toThrow("collision");
  expect(remove).toHaveBeenCalledTimes(2);
});
