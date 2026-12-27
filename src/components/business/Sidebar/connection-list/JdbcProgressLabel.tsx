import { useTranslation } from "react-i18next";
import type { JdbcProgress } from "@/services/types/jdbc";

export function JdbcProgressLabel({ progress }: { progress?: JdbcProgress }) {
  const { t } = useTranslation();
  if (!progress) return null;
  const { phase, attempt, received, total } = progress;
  const percent =
    total && total > 0
      ? Math.min(100, Math.floor((received / total) * 100))
      : undefined;
  return (
    <span className="inline-flex flex-wrap items-center gap-2 tabular-nums">
      {attempt > 1 && t("connection.dialog.jdbc.attempt", { attempt })}
      {phase === "download" ? (
        <>
          <progress
            aria-label={t("connection.dialog.jdbc.transfer")}
            className="h-1.5 w-28 accent-primary"
            value={percent}
            max={100}
          />
          {percent !== undefined
            ? `${percent}%`
            : `${(received / 1048576).toFixed(1)} MiB`}
        </>
      ) : (
        t(`connection.dialog.jdbc.${phase}`)
      )}
    </span>
  );
}
