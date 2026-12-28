import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogCancel,
  AlertDialogAction,
} from "@/components/ui/alert-dialog";
import { invalidateJdbcTables } from "@/lib/jdbc-refresh";
import { errorMessage } from "@/lib/errors";
import { jdbcApi } from "@/services/api/jdbc";
import type { JdbcSession, JdbcSessionAction } from "@/services/types/jdbc";

type Decision = { kind: "commit" | "rollback" | "auto"; revision: string };

const changed = "dbpaw:jdbc-session-changed";

export function JdbcSessionBar({
  id,
  executing,
}: {
  id: number;
  executing: boolean;
}) {
  const { t } = useTranslation();
  const label = (key: string) => t("connection.dialog.jdbc.session." + key);
  const [state, setState] = useState<JdbcSession | null>();
  const [failed, setFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [draft, setDraft] = useState<string>();
  const [decision, setDecision] = useState<Decision>();
  const serial = useRef(0);

  useEffect(() => {
    if (saving) return;
    let active = true;
    async function read() {
      const ticket = ++serial.current;
      try {
        const info = await jdbcApi.jdbc.session(id, { kind: "status" });
        if (!active || ticket !== serial.current) return;
        setState(info);
        setFailed(false);
      } catch {
        if (active && ticket === serial.current) setFailed(true);
      }
    }
    void read();
    const timer = window.setInterval(() => {
      if (!document.hidden) void read();
    }, 3000);
    window.addEventListener(changed, read);
    return () => {
      active = false;
      clearInterval(timer);
      window.removeEventListener(changed, read);
    };
  }, [id, executing, saving]);

  async function send(action: JdbcSessionAction) {
    if (saving) return;
    serial.current++;
    setSaving(true);
    try {
      const info = await jdbcApi.jdbc.session(id, action);
      setState(info);
      setFailed(false);
      setDraft(undefined);
      if (["commit","rollback","auto"].includes(action.kind))
        invalidateJdbcTables(id);
      if (action.kind === "commit") toast.success(label("committed"));
      if (action.kind === "rollback") toast.success(label("rolled"));
      if (action.kind === "timeout") toast.success(label("updated"));
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setSaving(false);
      window.dispatchEvent(new Event(changed));
    }
  }

  const busy = saving || executing || state?.busy;
  const status = failed
    ? "unknown"
    : busy
      ? "busy"
      : state === undefined
        ? "checking"
        : !state
          ? "disconnected"
          : state.lost
            ? "lost"
            : "connected";
  const enabled = status === "connected";
  const seconds = draft ?? String(state?.timeoutSeconds ?? 0);
  const valid = /^\d+$/.test(seconds) && Number(seconds) <= 110;
  const stale = decision && decision.revision !== state?.revision;
  const button = "h-7 px-2 text-xs";
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-muted/20 px-3 py-1 text-xs">
      <span role="status" className="inline-flex items-center gap-1.5">
        <span
          className={
            "size-2 rounded-full " +
            (enabled
              ? "bg-emerald-500"
              : busy
                ? "bg-amber-500"
                : "bg-muted-foreground")
          }
        />
        JDBC · {label(status)}
      </span>
      {state && !state.lost ? (
        <>
          <span
            title={label("shared")}
            className={
              state.autoCommit
                ? "text-muted-foreground"
                : "font-medium text-amber-700 dark:text-amber-400"
            }
          >
            {label(state.autoCommit ? "automatic" : "manual")}
            {state.pending && <strong> · {label("pending")}</strong>}
          </span>
          {state.autoCommit ? (
            <Button
              className={button}
              variant="outline"
              title={label("shared")}
              disabled={!enabled}
              onClick={() => send({ kind: "manual", revision: state.revision })}
            >
              {label("begin")}
            </Button>
          ) : (
            (["commit", "rollback", "auto"] as const).map((kind) => (
              <Button
                key={kind}
                className={button}
                variant={kind === "commit" ? "default" : "outline"}
                disabled={!enabled}
                onClick={() => setDecision({ kind, revision: state.revision })}
              >
                {label(kind)}
              </Button>
            ))
          )}
          <label
            title={label("hint")}
            className="ml-auto flex items-center gap-1.5"
          >
            {label("timeout")}
            <input
              type="number"
              min={0}
              max={110}
              step={1}
              value={seconds}
              disabled={!enabled}
              aria-invalid={!valid}
              className="h-7 w-16 rounded border bg-background px-1 aria-invalid:border-destructive"
              onChange={(e) => setDraft(e.target.value)}
            />
          </label>
          <Button
            variant="outline"
            className={button}
            disabled={
              !enabled || !valid || Number(seconds) === state.timeoutSeconds
            }
            onClick={() =>
              send({
                kind: "timeout",
                revision: state.revision,
                seconds: Number(seconds),
              })
            }
          >
            {label("apply")}
          </Button>
          {!state.autoCommit && (
            <span className="basis-full text-muted-foreground">
              {label("shared")}
            </span>
          )}
        </>
      ) : (
        state !== undefined && (
          <Button
            className={button}
            variant="outline"
            disabled={!!busy}
            onClick={() => send({ kind: "connect" })}
          >
            {label(state?.lost ? "reconnect" : "connect")}
          </Button>
        )
      )}
      {decision && (
        <AlertDialog
          open
          onOpenChange={(open) => {
            if (!open) setDecision(undefined);
          }}
        >
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{label(decision.kind)}</AlertDialogTitle>
              <AlertDialogDescription>
                {label(stale ? "stale" : "warn")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{label("cancel")}</AlertDialogCancel>
              <AlertDialogAction
                disabled={!enabled || !!stale}
                onClick={() => send(decision)}
              >
                {label("confirm")}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </div>
  );
}
