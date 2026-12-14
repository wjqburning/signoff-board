import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage, type BoardHost, type NotificationStatus } from "./contract";
import { BackupSettings, type BackupProps } from "./backups";
import { TaskTransfer, type TransferProps } from "./task-transfer";
import { AgentSettings } from "./agents";
import { Choice } from "./controls";
import { useI18n } from "./i18n";
import { AppPage } from "./page";
import type { ThemePreference } from "./theme";

export function useNotifications(configure: BoardHost["notifications"]) {
  const { locale } = useI18n();
  const [status, setStatus] = useState<NotificationStatus | null>(null);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const request = useRef(0);
  const update = useCallback(async (enabled: boolean | null) => {
    if (!configure) return;
    const id = ++request.current;
    setPending(true);
    setError("");
    try {
      const result = await configure(enabled, locale);
      if (request.current === id) setStatus(result);
    } catch (cause) {
      if (request.current === id) setError(errorMessage(cause));
    } finally {
      if (request.current === id) setPending(false);
    }
  }, [configure, locale]);
  useEffect(() => { void update(null); }, [update]);
  return { status, error, pending, update };
}

function NotificationSettings({ status, error, pending, update }: ReturnType<typeof useNotifications>) {
  const { t, diagnostic } = useI18n();
  useEffect(() => {
    if (pending || !status) return;
    const check = () => void update(null);
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, [pending, status, update]);
  if (!status && !error) return null;
  const enabled = status === "on" || status === "blocked";
  return <section className="settings-section" aria-labelledby="notification-title">
    <div className="lane-header">
      <h3 id="notification-title">{t("macOS notifications")}</h3>
      {status && status !== "unavailable" && <button type="button" role="switch"
        aria-labelledby="notification-title" aria-checked={enabled} disabled={pending}
        onClick={() => void update(!enabled)}>{t(enabled ? "On" : "Off")}</button>}
      {!status && <button type="button" disabled={pending} onClick={() => void update(null)}>{t("Refresh")}</button>}
    </div>
    <p className="muted">{t(status === "unavailable" ? "Open the packaged macOS app to use notifications." :
      "While the app is running, get alerts for tasks due today or overdue, cleared blockers, returned or released tasks, new submissions, new defects and Agents quiet for an hour.")}</p>
    {status === "blocked" && <p role="status">{t("Allow notifications for Signoff Board in System Settings.")}</p>}
    {error && <p role="alert" className="error">{diagnostic(error)}</p>}
  </section>;
}

export function Settings({ theme, selectTheme, notifications, projects, onImported, ...backups }: BackupProps & TransferProps & {
  theme: ThemePreference;
  selectTheme: (value: string) => void;
  notifications: ReturnType<typeof useNotifications>;
}) {
  const { preference, selectLanguage, t } = useI18n();
  const [operation, setOperation] = useState<"backup" | "transfer">();
  function pending(kind: "backup" | "transfer", busy: boolean) {
    setOperation(busy ? kind : undefined);
    backups.onPendingChange(busy);
  }
  return <AppPage id="settings-page" title={t("Settings")}>
    <div className="page-form">
      <div className="settings-preferences">
        <Choice label={t("Theme")} value={theme} onChange={selectTheme}
          options={[
            { value: "auto", label: t(document.documentElement.dataset.host === "desktop" ? "Follow system" : "Follow host") },
            { value: "light", label: t("Light") },
            { value: "dark", label: t("Dark") },
          ]} />
        <Choice label={t("Interface language")} value={preference} onChange={selectLanguage}
          options={[
            { value: "system", label: t("Follow system") },
            { value: "zh-CN", label: "简体中文" },
            { value: "en", label: "English" },
          ]} />
        <NotificationSettings {...notifications} />
      </div>
      <AgentSettings tool={backups.tool} />
      <div className="settings-data" inert={operation === "backup"}>
        <TaskTransfer tool={backups.tool} projects={projects} onImported={onImported}
          onPendingChange={busy => pending("transfer", busy)} />
      </div>
      <div className="settings-data" inert={operation === "transfer"}>
        <BackupSettings {...backups} onPendingChange={busy => pending("backup", busy)} />
      </div>
    </div>
  </AppPage>;
}
