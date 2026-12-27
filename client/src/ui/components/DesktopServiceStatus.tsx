import { Show, createMemo, createSignal } from "solid-js";
import { Portal } from "solid-js/web";
import { desktopService, serviceStatus, servicePaused, retryDesktopService, ownershipActions, pausedSettingsBody, firstChoicePending, serviceRepair, serviceRepairAvailable, serviceNeedsRestart } from "../../store/desktopService";
import { catalog } from "../../store/catalog";
import { toast } from "../../store/ui";
import { tr } from "../../i18n";
import { lazyView } from "../lazy-view";
import { LazyBoundary } from "../lazy-boundary";
// Opened on demand, outside the entry chunk (zerus-ycycu).
const MigrationReportDialog = lazyView(() => import("./MigrationReportDialog"), (m) => m.MigrationReportDialog);
const TaskMessageInputsDialog = lazyView(() => import("./TaskMessageInputsDialog"), (m) => m.TaskMessageInputsDialog);

const repairOffered = () => serviceRepairAvailable(desktopService.state()) || serviceRepair.busy();
/** Only empty list/detail placeholders use this. A known computer can
 * outlive the connection and must not hide an explicit Resume action. */
export const servicePausedEmpty = () => {
  const paused = servicePaused(desktopService.state());
  return paused === "resume" || ((!!paused || firstChoicePending(desktopService.state()) || repairOffered())
    && !Object.keys(catalog.computers).length);
};

const resume = () => void ownershipActions.rearm().catch(error => toast(tr("Background service"), String(error), "error", true));
const resumeBlocked = () => ownershipActions.busy() || !!desktopService.state()?.notification_ownership?.running;
export function RepairServiceButton(props: { primary?: boolean }) {
  const repair = () => void serviceRepair.run().catch(() => {
    if (!desktopService.state()?.connected) toast(tr("Background service"),
      tr("Could not confirm service recovery. Check the service status or run zerus-setup in Terminal."), "error", true);
  });
  return <button type="button" class={props.primary ? "btn primary" : "btn small ghost"}
    disabled={serviceRepair.busy() || resumeBlocked()} onClick={repair}>
    {serviceRepair.busy() ? tr("Restoring service…") : tr("Restore service")}
  </button>;
}
/** Settings > Background service shows the service state (and, after an interrupted change, its review). */
const openServiceSettings = () => void import("../screens/settings/sections").then(({ openSettings }) => openSettings("service"));

/**
 * The empty main area while background work is paused. Its one action is
 * Resume where the native helper offers it, otherwise the Settings page that
 * shows the service state (Windows).
 */
export function PausedServiceDetail() {
  const settings = () => servicePaused(desktopService.state()) === "settings" || firstChoicePending(desktopService.state());
  return (
    <div class="detail-empty paused-service">
      <Show when={!repairOffered()} fallback={<>
        <h2>{tr("Background service unavailable")}</h2>
        <p>{tr("Restore the local service to reconnect to your sessions. Your background work settings will stay the same.")}</p>
        <RepairServiceButton primary />
      </>}>
        <h2>{firstChoicePending(desktopService.state()) ? tr("Turning on background mode") : tr("Background work is paused")}</h2>
        <Show when={settings()} fallback={<>
          <p>{desktopService.state()?.notification_ownership?.status?.rearm_required
            ? tr("Background access was revoked. Resume background work to load sessions on this computer.")
            : tr("Zerus runs your sessions through a background service, which stays paused until you resume it.")}</p>
          <button type="button" class="btn primary" disabled={resumeBlocked()} onClick={resume}>{tr("Resume background work")}</button>
        </>}>
          <p>{pausedSettingsBody(desktopService.state())}</p>
          <button type="button" class="btn primary" onClick={openServiceSettings}>{tr("Open background service settings")}</button>
        </Show>
      </Show>
    </div>
  );
}

export function DesktopServiceStatus(props: { counts?: boolean }) {
  const [reviewOrigin, setReviewOrigin] = createSignal<HTMLElement>();
  const [inputsOrigin, setInputsOrigin] = createSignal<HTMLElement>();
  const [focused, setFocused] = createSignal(false);
  let summary: HTMLSpanElement | undefined;
  const status = createMemo(() => serviceStatus(desktopService.state()));
  const counts = () => desktopService.state()?.attention_counts?.aggregate;
  const details = () => [status()?.details, props.counts ? `${tr("Shared host attention (excludes this device's review marks)")}: ${counts()?.attention ?? tr("Unknown")}${counts()?.complete ? "" : `; ${tr("Incomplete")}`}` : ""].filter(Boolean).join("\n");
  return <Show when={status()}>{(view) => <>
    <Show when={props.counts || !view().healthy || view().review || view().inputsReview || view().ownership || view().manualRefresh || view().modeReview}>
    <div class="desktop-service-status" role="status" classList={{ healthy: view().healthy }}>
      <span ref={summary} class="service-summary" title={details()} aria-label={details()} tabIndex={0}
        aria-describedby={focused() ? "service-status-details" : undefined}
        onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
        onKeyDown={(event) => { if (event.key === "Escape") setFocused(false); }}>
        <span class="state-dot" classList={{ ready: view().healthy, attention: !view().healthy }} />{view().label}
      </span>
      <Show when={view().review}>
        <button type="button" class="btn small ghost" aria-label={tr("Review migration report")} onClick={(event) => setReviewOrigin(event.currentTarget)}>{tr("Review")}</button>
      </Show>
      <Show when={view().inputsReview}>
        <button type="button" class="btn small ghost" onClick={(event) => setInputsOrigin(event.currentTarget)}>{tr("Review message copies")}</button>
      </Show>
      <Show when={view().manualRefresh && !props.counts}>
        <button type="button" class="btn small ghost" onClick={openServiceSettings}>{serviceNeedsRestart(desktopService.state()) ? tr("Open background service settings") : tr("Review service update")}</button>
      </Show>
      <Show when={view().modeReview && !props.counts}>
        <button type="button" class="btn small ghost" onClick={openServiceSettings}>{tr("Review interrupted mode change")}</button>
      </Show>
      <Show when={repairOffered()} fallback={
        <Show when={view().retry}><button type="button" class="btn small ghost" onClick={() => void retryDesktopService().catch(error => toast(tr("Background service"), String(error), "error", true))}>{tr("Retry now")}</button></Show>
      }><RepairServiceButton /></Show>
      <Show when={view().ownership === "check"} fallback={
        <Show when={view().ownership === "rearm"}>
          <button type="button" class="btn small ghost" disabled={resumeBlocked()} onClick={resume}>{tr("Resume background work")}</button>
        </Show>
      }>
        <button type="button" class="btn small ghost"
          disabled={ownershipActions.busy() || desktopService.state()?.notification_ownership?.running}
          onClick={() => void ownershipActions.check().catch(error => toast(tr("Background service"), String(error), "error", true))}>{tr("Check result")}</button>
      </Show>
    </div>
    <Show when={props.counts && view().componentHint}>{hint =>
      <p class="set-group-hint">{hint()}</p>
    }</Show>
    <Show when={focused()}><Portal><div id="service-status-details" class="service-status-details" role="tooltip">{details()}</div></Portal></Show>
    </Show>
    <Show when={reviewOrigin()}>{(origin) => <LazyBoundary floating><MigrationReportDialog origin={origin()} close={() => setReviewOrigin(undefined)} /></LazyBoundary>}</Show>
    <Show when={inputsOrigin()}>{(origin) => <LazyBoundary floating><TaskMessageInputsDialog origin={origin()} fallback={() => summary} close={() => setInputsOrigin(undefined)} /></LazyBoundary>}</Show>
  </>}</Show>;
}
