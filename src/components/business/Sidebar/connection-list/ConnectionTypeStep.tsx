import { useTranslation } from "react-i18next";
import { jdbcPresetLabel, jdbcChoices, type JdbcPreset } from "@/lib/connection-form/jdbc";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent } from "@/components/ui/card";
import { cn } from "@/components/ui/utils";
import { DRIVER_REGISTRY } from "@/lib/driver-registry";
import type { Driver } from "@/services/api";

interface ConnectionTypeStepProps {
  selectedDriver: Driver;
  onSelect: (driver: Driver, preset?: JdbcPreset) => void;
  previewLabel: string;
}

const isPreviewDriver = (driver: Driver) =>
  DRIVER_REGISTRY.find((item) => item.id === driver)?.importCapability ===
  "unsupported";

export function ConnectionTypeStep({
  selectedDriver,
  onSelect,
  previewLabel,
}: ConnectionTypeStepProps) {
  const { t } = useTranslation();
  return (
    <div className="grid gap-4">
      <section className="grid gap-2">
        <h3 className="text-sm font-medium">
          {t("connection.dialog.jdbc.quick")}
        </h3>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          {jdbcChoices.map((p) => (
            <button
              key={p.name}
              type="button"
              onClick={() => onSelect("jdbc", p)}
              className="rounded-lg border px-2 py-2 text-sm font-medium transition-colors hover:border-primary/50 hover:bg-accent/30"
            >
              {jdbcPresetLabel(p.name, t) + " · JDBC"}
            </button>
          ))}
        </div>
      </section>
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4 border-t pt-4">
        {DRIVER_REGISTRY.map((driver) => (
          <button
            key={driver.id}
            type="button"
            className="text-left"
            onClick={() => onSelect(driver.id)}
          >
            <Card
              className={cn(
                "relative h-full transition-colors hover:border-primary/50 hover:bg-accent/30",
                selectedDriver === driver.id && "border-primary bg-accent/20",
              )}
            >
              <CardContent className="flex h-full flex-col gap-3 p-4">
                {isPreviewDriver(driver.id) ? (
                  <Badge
                    variant="outline"
                    className="absolute top-3 right-3 font-normal"
                  >
                    {previewLabel}
                  </Badge>
                ) : null}
                <div className="flex h-full flex-col items-center justify-center gap-3 py-1 text-center">
                  <div className="flex h-16 w-16 items-center justify-center rounded-2xl border bg-muted/40 [&_svg]:h-8 [&_svg]:w-8">
                    {driver.icon()}
                  </div>
                  <div className="text-base font-medium">{driver.label}</div>
                </div>
              </CardContent>
            </Card>
          </button>
        ))}
      </div>
    </div>
  );
}
