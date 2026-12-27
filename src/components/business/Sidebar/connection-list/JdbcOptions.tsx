import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import {
  central,
  normalizeMirror,
  parseJdbcProperties,
} from "@/lib/connection-form/jdbc-properties";

export function JdbcProperties({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const invalid = !parseJdbcProperties(value);
  return (
    <details className="min-w-0 rounded-md border px-3 py-2 text-sm">
      <summary className="cursor-pointer font-medium">
        {t("connection.dialog.jdbc.advanced")}
        {value.trim() &&
          ` (${value.split("\n").filter((line) => line.trim()).length})`}
      </summary>
      <div className="mt-2 grid gap-2">
        <Label htmlFor={id}>{t("connection.dialog.jdbc.properties")}</Label>
        <Textarea
          id={id}
          value={value}
          aria-invalid={invalid}
          onChange={(e) => onChange(e.target.value)}
          spellCheck={false}
          className="min-h-20 font-mono text-xs"
          placeholder="connectTimeout=10"
        />
        <p className="text-xs text-muted-foreground">
          {t("connection.dialog.jdbc.propertyHint")}
        </p>
        {invalid && (
          <p role="alert" className="text-xs text-destructive">
            {t("connection.dialog.jdbc.invalidProperties")}
          </p>
        )}
      </div>
    </details>
  );
}

export function JdbcMirror({
  current,
  disabled,
  apply,
}: {
  current: string;
  disabled: boolean;
  apply: (url: string) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [draft, setDraft] = useState(current);
  const url = normalizeMirror(draft);
  return (
    <details className="min-w-0 rounded-md border px-3 py-2 text-sm">
      <summary className="cursor-pointer break-all">
        {t("connection.dialog.jdbc.mirror")} ·{" "}
        {current === central ? "Maven Central" : current}
      </summary>
      <div className="mt-2 grid min-w-0 gap-2">
        <Label htmlFor={id}>{t("connection.dialog.jdbc.mirrorUrl")}</Label>
        <Input
          type="text"
          inputMode="url"
          autoComplete="off"
          id={id}
          value={draft}
          disabled={disabled}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.preventDefault();
          }}
          onChange={(e) => setDraft(e.target.value)}
          placeholder={central}
          aria-invalid={!url}
        />
        <p className="text-xs text-muted-foreground">
          {t("connection.dialog.jdbc.mirrorHint")}
        </p>
        {!url && (
          <p role="alert" className="text-xs text-destructive">
            {t("connection.dialog.jdbc.invalidMirror")}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            disabled={disabled || !url || url === current}
            onClick={() => url && apply(url)}
          >
            {t("connection.dialog.jdbc.applyMirror")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={disabled || (current === central && draft === current)}
            onClick={() => {
              setDraft(central);
              if (current !== central) apply(central);
            }}
          >
            {t("connection.dialog.jdbc.restoreMirror")}
          </Button>
        </div>
      </div>
    </details>
  );
}
