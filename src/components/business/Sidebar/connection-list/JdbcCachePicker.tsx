import { useTranslation } from "react-i18next";
import type { JdbcInventory } from "@/services/types/jdbc";

function size(bytes: number) {
  return bytes < 1048576
    ? `${Math.ceil(bytes / 1024)} KiB`
    : `${(bytes / 1048576).toFixed(1)} MiB`;
}

export function JdbcCachePicker({
  cache,
  selected,
  onSelect,
}: {
  cache: JdbcInventory["cache"];
  selected: string;
  onSelect: (coordinate: string) => void;
}) {
  const { t } = useTranslation();
  if (!cache.length) return null;
  const label = t("connection.dialog.jdbc.cache");
  const total = cache.reduce((sum, item) => sum + item.bytes, 0);
  return (
    <div className="grid min-w-0 gap-1.5 text-sm">
      <div className="flex items-center justify-between gap-2">
        <label htmlFor="jdbc-cache">{label}</label>
        <span className="text-xs text-muted-foreground">
          {cache.length} JAR · {size(total)}
        </span>
      </div>
      <select
        id="jdbc-cache"
        value={selected}
        onChange={(event) => onSelect(event.target.value)}
        className="h-9 w-full min-w-0 rounded-md border border-input bg-background px-2 font-mono text-xs"
      >
        <option value="">{t("connection.dialog.jdbc.pickCache")}</option>
        {cache.map(({ coordinate, bytes }) => (
          <option key={coordinate} value={coordinate}>
            {coordinate} · {size(bytes)}
          </option>
        ))}
      </select>
      {selected && (
        <p className="text-xs text-muted-foreground">
          {t("connection.dialog.jdbc.verifyHint")}
        </p>
      )}
    </div>
  );
}
