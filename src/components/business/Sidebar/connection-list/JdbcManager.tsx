import { jdbcPresetLabel } from "@/lib/connection-form/jdbc";
import { JdbcProperties, JdbcMirror } from "./JdbcOptions";
import {
  central,
  parseJdbcProperties,
} from "@/lib/connection-form/jdbc-properties";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Coffee, Download, Settings2 } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { errorMessage } from "@/lib/errors";
import jdbcPresets from "@/lib/jdbc-presets.json";
import { JdbcVersions } from "./JdbcVersions";
import { withDriverVersion } from "@/lib/connection-form/jdbc-versions";
import { JdbcCachePicker } from "./JdbcCachePicker";
import { JdbcProgressLabel } from "./JdbcProgressLabel";
import type { JdbcProgress } from "@/services/types/jdbc";
import { jdbcApi } from "@/services/api/jdbc";
import { isTauri } from "@/services/platform";
import type {
  JdbcEntry,
  JdbcInventory,
  JdbcProfile,
} from "@/services/types/jdbc";

const selectStyle =
  "h-9 w-full min-w-0 rounded-md border border-input bg-background px-2 text-sm";
const api = jdbcApi.jdbc;

function draftFor(entry?: JdbcEntry, id = "") {
  const preset = entry
    ? (jdbcPresets.find((p) => p.driver === entry.profile.class) ??
      jdbcPresets[jdbcPresets.length - 1])
    : jdbcPresets[0];
  return {
    propertyText: Object.entries(entry?.profile.properties ?? {})
      .map(([key, value]) => `${key}=${value}`)
      .join("\n"),
    editing: entry?.id ?? "",
    id: entry?.id ?? id,
    preset: preset.name,
    coordinate: entry ? "" : preset.coordinate,
    profile: entry?.profile ?? {
      class: preset.driver,
      url: preset.url,
      jars: [] as string[],
    },
  };
}

export function JdbcManager({
  value,
  onChange,
}: {
  value: string;
  onChange: (id: string) => void;
}) {
  const { t } = useTranslation();
  const text = (key: string) => t("connection.dialog.jdbc." + key);
  const [inventory, setInventory] = useState<JdbcInventory>();
  const [visible, setVisible] = useState(false);
  const [draft, setDraft] = useState(() => draftFor());
  const [busy, setBusy] = useState("");
  const [progress, setProgress] = useState<JdbcProgress>();
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [reload, setReload] = useState(0);
  const { id, profile, editing, coordinate } = draft;
  const extra = parseJdbcProperties(draft.propertyText);
  const profiles = inventory?.profiles ?? [];
  const cached = inventory?.cache.find(
    (entry) => entry.coordinate === coordinate.trim(),
  );
  const selectVersion = (coordinate: string) =>
    setDraft((prev) => ({ ...prev, coordinate }));
  const saveLabel = !coordinate.trim()
    ? "save"
    : cached
      ? "saveCached"
      : "saveDownload";
  const validId = /^[a-zA-Z0-9_-]{1,80}$/.test(id);
  const update = (patch: Partial<JdbcProfile>) =>
    setDraft((prev) => ({ ...prev, profile: { ...prev.profile, ...patch } }));
  useEffect(() => {
    let active = true;
    api
      .inventory()
      .then((data) => {
        if (!active) return;
        setInventory(data);
        setDraft((current) => {
          const existing = data.profiles.find((p) => p.id === current.id);
          return existing && !current.editing ? draftFor(existing) : current;
        });
      })
      .catch((e) => {
        if (active) setError(errorMessage(e));
      });
    return () => {
      active = false;
    };
  }, [reload]);

  const choose = (item?: JdbcEntry, initial = "") => {
    setDraft(draftFor(item, initial));
    setConfirm(false);
    setError("");
  };
  const run = async (label: string, action: () => Promise<void>) => {
    setError("");
    setProgress(undefined);
    setBusy(label);
    setConfirm(false);
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy("");
    }
  };
  const addJars = (paths: string[]) => {
    const jars = paths.reduce(withDriverVersion, profile.jars);
    setDraft((prev) => ({
      ...prev,
      coordinate: "",
      profile: { ...prev.profile, jars },
    }));
    return jars;
  };
  const download = async () =>
    addJars([await api.download(coordinate.trim(), setProgress)]);
  const save = () =>
    run(coordinate.trim() ? "downloading" : "saving", async () => {
      if (!extra) return;
      const jars = coordinate.trim() ? await download() : profile.jars;
      setBusy("saving");
      await api.save(
        id,
        {
          ...extra,
          class: profile.class.trim(),
          url: profile.url.trim(),
          jars,
        },
        !!editing,
      );
      onChange(id);
      setVisible(false);
      setReload((n) => n + 1);
    });
  const remove = () =>
    run("saving", async () => {
      await api.remove(editing);
      if (value === editing) onChange("");
      choose();
      setInventory(await api.inventory());
    });
  return (
    <div className="grid gap-2">
      <Label htmlFor="jdbc-profile">
        {t("connection.dialog.fields.jdbcProfile")}
      </Label>
      <div className="flex gap-2">
        <Input
          id="jdbc-profile"
          list="jdbc-options"
          value={value}
          placeholder="h2"
          onChange={(e) => onChange(e.target.value)}
        />
        <datalist id="jdbc-options">
          {profiles.map((p) => (
            <option key={p.id} value={p.id} />
          ))}
        </datalist>
        <Button
          type="button"
          variant="outline"
          onClick={() => {
            const selected = profiles.find((p) => p.id === value);
            choose(selected, value);
            setVisible(true);
            if (!inventory) setReload((n) => n + 1);
          }}
        >
          <Settings2 />
          {text("manage")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("connection.dialog.fields.jdbcHint")}
      </p>
      <Dialog
        open={visible}
        onOpenChange={(next) => {
          if (!busy) setVisible(next);
        }}
      >
        {visible && <DialogContent
          className="max-h-[90vh] overflow-y-auto sm:max-w-2xl"
          onKeyDown={(e) => {
            if (e.key === "Enter" && e.target instanceof HTMLInputElement)
              e.preventDefault();
            e.stopPropagation();
          }}
        >
          <DialogHeader>
            <DialogTitle>{text("title")}</DialogTitle>
            <DialogDescription>{text("description")}</DialogDescription>
          </DialogHeader>
          {!inventory && !error && <p>{t("common.loading")}</p>}
          {!inventory && error && (
            <Button
              type="button"
              onClick={() => {
                setError("");
                setReload((n) => n + 1);
              }}
            >
              {text("retry")}
            </Button>
          )}
          {inventory && (
            <fieldset className="grid min-w-0 gap-4" disabled={!!busy}>
              <div className="flex items-center gap-3 rounded-md border bg-muted/40 p-3">
                <Coffee className="size-5" />
                <div className="flex-1 text-sm">
                  <div className="font-medium">{text("runtime")}</div>
                  <div className="text-xs text-muted-foreground">
                    {inventory.java
                      ? text(inventory.managed ? "managed" : "system") +
                        " · Java " +
                        inventory.java
                      : text("unavailable")}
                  </div>
                </div>
                {!inventory.java && (
                  <Button
                    type="button"
                    size="sm"
                    loading={busy === "installing"}
                    onClick={() =>
                      run("installing", async () => {
                        await api.install(setProgress);
                        setInventory(await api.inventory());
                      })
                    }
                  >
                    <Download />
                    {text("install")}
                  </Button>
                )}
              </div>
              {inventory.invalid.length > 0 && (
                <p className="text-xs text-amber-600">
                  {text("invalid")} · {inventory.invalid.join(", ")}
                </p>
              )}
              <div className="grid gap-3 sm:grid-cols-2">
                <label className="grid gap-1.5 text-sm">
                  {text("saved")}
                  <select
                    className={selectStyle}
                    value={editing}
                    onChange={(e) =>
                      choose(profiles.find((p) => p.id === e.target.value))
                    }
                  >
                    <option value="">{text("newProfile")}</option>
                    {profiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.id}
                        {p.ready ? "" : " · " + text("missing")}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="grid gap-1.5 text-sm">
                  {text("preset")}
                  <select
                    className={selectStyle}
                    value={draft.preset}
                    onChange={(e) => {
                      const p = jdbcPresets.find(
                        (p) => p.name === e.target.value,
                      )!;
                      setDraft({
                        ...draft,
                        propertyText: "",
                        preset: p.name,
                        coordinate: p.coordinate,
                        profile: { class: p.driver, url: p.url, jars: [] },
                      });
                      setConfirm(false);
                    }}
                  >
                    {jdbcPresets.map((p) => (
                      <option key={p.name} value={p.name}>
                        {jdbcPresetLabel(p.name, t)}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="grid gap-1.5 text-sm">
                  {t("connection.dialog.fields.jdbcProfile")}
                  <Input
                    value={id}
                    disabled={!!editing}
                    placeholder="h2_dev"
                    onChange={(e) => setDraft({ ...draft, id: e.target.value })}
                  />
                  {id && !validId && (
                    <span className="text-xs text-destructive">
                      {text("idHint")}
                    </span>
                  )}
                </label>
                <label className="grid gap-1.5 text-sm">
                  {text("class")}
                  <Input
                    value={profile.class}
                    onChange={(e) => update({ class: e.target.value })}
                  />
                </label>
              </div>
              <div className="grid gap-1.5">
                <Label htmlFor="jdbc-url">{text("url")}</Label>
                <Input
                  id="jdbc-url"
                  className="font-mono"
                  value={profile.url}
                  onChange={(e) => update({ url: e.target.value })}
                />
                <span className="text-xs text-muted-foreground">
                  {text("credentials")}
                </span>
              </div>
              <div className="grid min-w-0 gap-2 border-t pt-3">
                <JdbcProperties
                  value={draft.propertyText}
                  onChange={(propertyText) =>
                    setDraft((prev) => ({ ...prev, propertyText }))
                  }
                />
                <JdbcMirror
                  key={inventory.mirror}
                  current={inventory.mirror}
                  disabled={!!busy}
                  apply={(url) =>
                    run("savingMirror", async () => {
                      await api.setMirror(url);
                      setInventory(await api.inventory());
                    })
                  }
                />
                <JdbcVersions
                  jars={profile.jars}
                  cache={inventory.cache}
                  coordinate={coordinate}
                  onSelect={selectVersion}
                />
                <JdbcCachePicker
                  key={inventory.mirror + ":" + coordinate}
                  cache={inventory.cache}
                  selected={cached?.coordinate ?? ""}
                  onSelect={selectVersion}
                  inUse={
                    !!cached &&
                    (profile.jars.includes(cached.jar) ||
                      profiles.some((entry) =>
                        entry.profile.jars.includes(cached.jar),
                      ))
                  }
                  onUninstall={() => {
                    if (!cached) return;
                    void run("uninstalling", async () => {
                      await api.uninstall(cached.coordinate, inventory.mirror);
                      selectVersion("");
                      setInventory(await api.inventory());
                    });
                  }}
                />
                <Label htmlFor="jdbc-coordinate">
                  {text(
                    inventory.mirror === central
                      ? "coordinate"
                      : "mirrorCoordinate",
                  )}
                </Label>
                <div className="flex flex-wrap gap-2">
                  <Input
                    className="min-w-40 flex-1 font-mono"
                    id="jdbc-coordinate"
                    value={coordinate}
                    placeholder="group:artifact:version"
                    onChange={(e) =>
                      setDraft({ ...draft, coordinate: e.target.value })
                    }
                  />
                  <Button
                    type="button"
                    variant="outline"
                    disabled={!coordinate.trim()}
                    onClick={() =>
                      run("downloading", async () => {
                        await download();
                        setInventory(await api.inventory());
                      })
                    }
                  >
                    {text(cached ? "useCached" : "download")}
                  </Button>
                  {isTauri() && (
                    <Button
                      type="button"
                      variant="outline"
                      onClick={() =>
                        run("local", async () => {
                          const paths = await open({
                            multiple: true,
                            filters: [{ name: "JAR", extensions: ["jar"] }],
                          });
                          if (paths?.length) addJars(paths);
                        })
                      }
                    >
                      {text("local")}
                    </Button>
                  )}
                </div>
                <p className="text-xs text-muted-foreground">
                  {text("offline")}
                </p>
                {profile.jars.map((jar, i) => (
                  <div
                    key={jar + i}
                    className="flex min-w-0 items-center gap-2 rounded-md bg-muted px-2"
                  >
                    <span
                      className="flex-1 truncate font-mono text-xs"
                      title={jar}
                    >
                      {jar}
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={() =>
                        update({
                          jars: profile.jars.filter((_, idx) => idx !== i),
                        })
                      }
                    >
                      {text("remove")}
                    </Button>
                  </div>
                ))}
              </div>
              {editing && (
                <p className="text-xs text-muted-foreground">
                  {text(confirm ? "deleteConfirm" : "replace")}
                </p>
              )}
              <div className="flex flex-wrap items-center justify-end gap-2">
                {editing && (
                  <Button
                    type="button"
                    className="mr-auto"
                    variant={confirm ? "destructive" : "ghost"}
                    onClick={() => (confirm ? remove() : setConfirm(true))}
                  >
                    {t("common.delete")}
                  </Button>
                )}
                <Button
                  type="button"
                  variant="outline"
                  onClick={() =>
                    confirm ? setConfirm(false) : setVisible(false)
                  }
                >
                  {t("common.cancel")}
                </Button>
                {!confirm && editing && (
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => {
                      onChange(editing);
                      setVisible(false);
                    }}
                  >
                    {text("use")}
                  </Button>
                )}
                {!confirm && (
                  <Button
                    type="button"
                    disabled={
                      !inventory.java ||
                      !validId ||
                      !extra ||
                      !profile.class.trim() ||
                      !profile.url.startsWith("jdbc:") ||
                      (!profile.jars.length && !coordinate.trim())
                    }
                    onClick={save}
                  >
                    {text(saveLabel)}
                  </Button>
                )}
              </div>
            </fieldset>
          )}
          {busy && (
            <p
              role="status"
              className="sticky bottom-0 flex flex-wrap items-center gap-2 rounded-md border bg-background p-2 text-sm shadow-sm"
            >
              {text(busy)}{" "}
              {busy !== "saving" && <JdbcProgressLabel progress={progress} />}
            </p>
          )}
          {error && (
            <p role="alert" className="break-words text-sm text-destructive">
              {error}
            </p>
          )}
        </DialogContent>}
      </Dialog>
    </div>
  );
}
