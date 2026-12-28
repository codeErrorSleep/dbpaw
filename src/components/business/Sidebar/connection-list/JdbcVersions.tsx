import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { managedDriver } from "@/lib/connection-form/jdbc-versions";
import type { JdbcInventory } from "@/services/types/jdbc";

export function JdbcVersions({
  jars,
  cache,
  coordinate,
  onSelect,
}: {
  jars: string[];
  cache: JdbcInventory["cache"];
  coordinate: string;
  onSelect: (coordinate: string) => void;
}) {
  const { t } = useTranslation();
  const drivers = new Map<string, string>();
  for (const jar of jars) {
    const item = managedDriver(jar);
    if (item && !drivers.has(item.key)) drivers.set(item.key, item.version);
  }
  return Array.from(drivers, ([key, version], index) => {
    const prefix = key + ":";
    const pending = coordinate.startsWith(prefix)
      ? coordinate.slice(prefix.length)
      : "";
    const list = "jdbc-versions-" + index;
    return (
      <div key={key} className="grid gap-1.5 rounded-md border p-3 text-sm">
        <strong className="break-all">
          {key} · {version}
        </strong>
        <label className="grid gap-1">
          {t("connection.dialog.jdbc.changeVersion")}
          <Input
            list={list}
            placeholder={version}
            value={pending}
            disabled={!!coordinate && !coordinate.startsWith(prefix)}
            onChange={(e) => {
              const version = e.target.value.trim();
              onSelect(version ? prefix + version : "");
            }}
          />
        </label>
        <datalist id={list}>
          {cache
            .filter((item) => item.coordinate.startsWith(prefix))
            .map((item) => (
              <option
                key={item.coordinate}
                value={item.coordinate.slice(prefix.length)}
              />
            ))}
        </datalist>
        <p className="text-xs text-muted-foreground">
          {pending
            ? t("connection.dialog.jdbc.versionPreview", {
                from: version,
                to: pending,
              })
            : t("connection.dialog.jdbc.versionHint")}
        </p>
      </div>
    );
  });
}
