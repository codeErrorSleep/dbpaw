import { JdbcProperties, JdbcMirror } from "./JdbcOptions";
import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2, Download, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  jdbcUrl,
  type DialogForm,
  type JdbcSetup,
} from "@/lib/connection-form/jdbc";
import { errorMessage } from "@/lib/errors";
import { JdbcProgressLabel } from "./JdbcProgressLabel";
import type { JdbcProgress } from "@/services/types/jdbc";
import { jdbcApi } from "@/services/api/jdbc";

const api = jdbcApi.jdbc;
type Status =
  | "checking"
  | "installing"
  | "downloading"
  | "ready"
  | "missing"
  | "error";

export function JdbcSetupFields({
  setup,
  setForm,
}: {
  setup: JdbcSetup;
  setForm: Dispatch<SetStateAction<DialogForm>>;
}) {
  const { t } = useTranslation();
  const { preset } = setup;
  const [status, setStatus] = useState<Status>("checking");
  const [mirror, setMirror] = useState("");
  const [missing, setMissing] = useState<string[]>([]);
  const [progress, setProgress] = useState<JdbcProgress>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const approvedMirror = useRef<string | null>(null);
  const url = jdbcUrl(setup);
  const memory = preset.url.startsWith("jdbc:h2:mem:");
  const busy =
    status === "checking" ||
    status === "installing" ||
    status === "downloading";

  useEffect(() => {
    let active = true;
    function report(event: JdbcProgress) {
      if (active) setProgress(event);
    }
    async function prepare() {
      setProgress(undefined);
      setStatus("checking");
      setError("");
      const inventory = await api.inventory(preset.coordinate);
      if (!active) return;
      setMirror(inventory.mirror);
      const needs = [];
      if (!inventory.java) needs.push("Temurin JRE 21");
      if (!inventory.cachedJar) needs.push(preset.coordinate);
      setMissing(needs);
      if (needs.length && approvedMirror.current !== inventory.mirror) {
        setStatus("missing");
        return;
      }
      if (!inventory.java) {
        setStatus("installing");
        await api.install(report);
        if (!active) return;
      }
      if (!inventory.cachedJar) {
        setProgress(undefined);
        setStatus("downloading");
      }
      const jar =
        inventory.cachedJar ?? (await api.download(preset.coordinate, report));
      if (!active) return;
      setForm((current) =>
        current.jdbcSetup?.preset === preset
          ? { ...current, jdbcSetup: { ...current.jdbcSetup, jar } }
          : current,
      );
      setStatus("ready");
    }
    void prepare().catch((e) => {
      if (!active) return;
      setError(errorMessage(e));
      setStatus("error");
    });
    return () => {
      active = false;
    };
  }, [attempt, preset, setForm]);

  async function changeMirror(url: string) {
    setStatus("checking");
    setError("");
    approvedMirror.current = null;
    setForm((current) =>
      current.jdbcSetup?.preset === preset
        ? { ...current, jdbcSetup: { ...current.jdbcSetup, jar: undefined } }
        : current,
    );
    try {
      await api.setMirror(url);
      setAttempt((n) => n + 1);
    } catch (e) {
      setError(errorMessage(e));
      setStatus("error");
    }
  }

  function update(
    field: "host" | "port" | "database" | "propertyText",
    value: string,
  ) {
    setForm((current) =>
      current.jdbcSetup
        ? { ...current, jdbcSetup: { ...current.jdbcSetup, [field]: value } }
        : current,
    );
  }
  return (
    <div className="grid gap-3">
      {!memory && (
        <div className="grid grid-cols-[minmax(0,1fr)_7rem] gap-3">
          <div className="grid gap-2">
            <Label htmlFor="jdbc-host">
              {t("connection.dialog.fields.host")}
            </Label>
            <Input
              id="jdbc-host"
              value={setup.host}
              onChange={(e) => update("host", e.target.value)}
            />
          </div>
          <div className="grid gap-2">
            <Label htmlFor="jdbc-port">
              {t("connection.dialog.fields.port")}
            </Label>
            <Input
              id="jdbc-port"
              inputMode="numeric"
              value={setup.port}
              onChange={(e) => update("port", e.target.value)}
            />
          </div>
        </div>
      )}
      <div className="grid gap-2">
        <Label htmlFor="jdbc-database">
          {preset.name === "Dameng"
            ? t("connection.dialog.jdbc.schema")
            : preset.name === "Oracle"
              ? t("connection.dialog.jdbc.service")
              : t("connection.dialog.fields.database")}
        </Label>
        <Input
          id="jdbc-database"
          value={setup.database}
          onChange={(e) => update("database", e.target.value)}
        />
        {memory && (
          <p className="text-xs text-muted-foreground">
            {t("connection.dialog.jdbc.memory")}
          </p>
        )}
        {url ? (
          <output
            aria-label={t("connection.dialog.jdbc.url")}
            className="break-all font-mono text-xs text-muted-foreground"
          >
            {url}
          </output>
        ) : (
          <p role="alert" className="text-xs text-destructive">
            {t("connection.dialog.jdbc.badAddress")}
          </p>
        )}
      </div>
      <JdbcProperties
        value={setup.propertyText ?? ""}
        onChange={(value) => update("propertyText", value)}
      />
      {mirror && (
        <JdbcMirror
          key={mirror}
          current={mirror}
          disabled={busy}
          apply={changeMirror}
        />
      )}
      <div
        className="flex flex-wrap items-center gap-2 rounded-lg border bg-muted/30 p-3 text-sm"
        aria-live="polite"
      >
        {busy && (
          <>
            <Loader2 className="size-4 animate-spin" />
            {t(`connection.dialog.jdbc.${status}`)}
            <JdbcProgressLabel progress={progress} />
          </>
        )}
        {status === "ready" && (
          <>
            <CheckCircle2 className="size-4 text-emerald-600" />
            {t("connection.dialog.jdbc.ready")}
          </>
        )}
        {!busy && status !== "ready" && (
          <>
            <div className="min-w-0 flex-1 basis-52 break-words">
              {error ? (
                <p role="alert" className="text-destructive">
                  {error}
                </p>
              ) : (
                <>
                  <p>{t("connection.dialog.jdbc.missingDeps")}</p>
                  <p className="text-xs text-muted-foreground">
                    {missing.join(" + ")}
                  </p>
                </>
              )}
            </div>
            <Button
              type="button"
              size="sm"
              onClick={() => {
                if (status === "missing") approvedMirror.current = mirror;
                setAttempt((n) => n + 1);
              }}
            >
              <Download className="size-4" />
              {error
                ? t("connection.dialog.jdbc.retry")
                : t("connection.dialog.jdbc.installAll")}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
