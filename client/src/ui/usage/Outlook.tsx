import "./outlook.css";
import { Show, createMemo } from "solid-js";
import { tr, uiLanguage } from "../../i18n";
import { Icon } from "../lib/icons";
import { fromProjected, period, remaining } from "../lib/usage";
import { bucketDay, clock, dateLabel, stamp } from "./time";
import type { Allowance, tokenOutlook } from "./forecast";
import { Pager } from "./Pager";
import { AgentTile } from "../sessions/SessionCard";
import { agentKind } from "../../store/catalog";

const percent = (n: number) => {
  const tiny = n > 0 && n < 0.1;
  return (tiny ? "<" : "") + (tiny ? 0.1 : n).toLocaleString(uiLanguage(), { maximumFractionDigits: 1 }) + "%";
};

function Quota(p: { row: Allowance; now: number; utc: boolean }) {
  const r = () => p.row;
  const danger = () => r().exhausted !== undefined;
  const when = (t: number) => dateLabel(bucketDay(t * 1000, p.utc)) + " " + clock(t * 1000, p.utc);
  const pace = () => r().pacePerDay;
  const budget = () => r().daily;
  // Same units on both sides of the marker, even in the final partial day.
  const rate = () => (pace() ?? 0) * Math.min(1, (r().reset - p.now) / 86400);
  const scale = () => Math.max(rate(), budget() ?? 0, 1) * 1.12;
  const estimate = () => r().projected;
  const reset = () => r().reset;
  const windowLabel = () => {
    const w = fromProjected(r().w, p.now);
    return !w.label && w.minutes && w.minutes % 1440 === 0 ? tr("%1d", w.minutes / 1440) : period(w);
  };
  return (
    <>
      <div title={tr("Full account limit. Checked %1", stamp(r().profile.checked! * 1000, p.utc))}>
        <span class="tu-inline">
          <AgentTile agent={agentKind(r().profile.agent)} size={16} />
          <span class="ell">{r().profile.label}</span>
        </span>
        <b class="ell">{tr("%1 used", percent(r().w.used))}</b>
        <span class="ell">
          {windowLabel()} / {tr("%1 left", percent(r().left))}
        </span>
      </div>
      <div
        title={tr("Remaining quota spread evenly to reset. The line marks the allowance and the bar shows your pace.")}
      >
        <span class="ell">
          {budget() === undefined || reset() - p.now <= 86400 ? tr("Until reset") : tr("Daily allowance")}
        </span>
        <b class="tu-inline">
          {percent(budget() ?? r().left)}
          <Show when={budget() !== undefined && pace() !== undefined && r().left > 0}>
            <span class="tu-rate ell">{tr("Pace %1", percent(rate()))}</span>
          </Show>
        </b>
        <Show
          when={budget() !== undefined && pace() !== undefined && r().left > 0}
          fallback={<span class="ell">{remaining((reset() - p.now) / 60)}</span>}
        >
          <span
            class="tu-gauge"
            classList={{ danger: danger() }}
            title={tr("Pace %1 / allowance %2", percent(rate()), percent(budget()!))}
          >
            <i style={{ width: (100 * rate()) / scale() + "%" }} />
            <em style={{ left: (100 * budget()!) / scale() + "%" }} />
          </span>
        </Show>
      </div>
      <div
        class="tu-demand"
        classList={{ danger: danger() }}
        title={tr("Projected demand at the current pace, as a percentage of the entire limit.")}
      >
        <span>{tr("At reset")}</span>
        <b>{estimate() === undefined ? "—" : (r().w.used === 100 ? "" : "≈") + percent(estimate()!)}</b>
        <span class="ell" title={r().exhausted ? stamp(r().exhausted! * 1000, p.utc) : undefined}>
          {r().w.used === 100
            ? tr("Limit reached")
            : r().exhausted !== undefined
              ? r().exhausted! <= p.now
                ? tr("May be exhausted")
                : tr("Runs out %1", when(r().exhausted!))
              : estimate() === undefined
                ? tr("Too early")
                : tr("On track")}
        </span>
      </div>
      <div title={stamp(reset() * 1000, p.utc)}>
        <span>{tr("Resets")}</span>
        <b class="ell">{when(reset())}</b>
        <span>{remaining((reset() - p.now) / 60)}</span>
      </div>
    </>
  );
}

export function Outlook(p: {
  prediction: ReturnType<typeof tokenOutlook>;
  utc: boolean;
  now: number;
  row?: Allowance;
  count: number;
  at: number;
  move: (i: number) => void;
  canRefresh: boolean;
  refresh: () => void;
  refreshing: boolean;
  failed: boolean;
  showFuture: boolean;
  toggle: () => void;
}) {
  const hint = createMemo(() => {
    const prediction = p.prediction;
    if (!prediction) return "";
    if (prediction.kind === "week")
      return tr("Based on %1 full days. Weekends use a separate average when possible.", prediction.sample);
    return prediction.kind === "rolling"
      ? tr("At the recorded pace over the last 24 hours.")
      : tr("At today's pace since midnight.");
  });
  return (
    <div class="tu-outlook" classList={{ "tu-no-quota": !p.row }}>
      <Show when={p.prediction}>
        {(prediction) => (
          <div title={hint()} class="tu-estimate">
            <span>
              {prediction().kind === "week"
                ? tr("Next 7 days")
                : prediction().kind === "rolling"
                  ? tr("Next 24 hours")
                  : tr("By midnight")}
            </span>
            <b title={prediction().tokens.toLocaleString(uiLanguage())}>
              ≈{prediction().tokens.toLocaleString(uiLanguage(), { notation: "compact", maximumFractionDigits: 1 })}
            </b>
            <Show when={prediction().kind === "week"} fallback={<span>{tr("Tokens")}</span>}>
              <button type="button" class="tu-projection-toggle" aria-pressed={p.showFuture} onClick={p.toggle}>
                {tr("Forecast")}
              </button>
            </Show>
          </div>
        )}
      </Show>
      <Show
        when={p.row}
        fallback={
          <Show when={p.canRefresh}>
            <span class="tu-stale">{p.failed ? tr("Could not refresh account limits") : tr("No recent limits")}</span>
          </Show>
        }
      >
        <Quota row={p.row!} now={p.now} utc={p.utc} />
      </Show>
      <Show when={p.canRefresh}>
        <div class="tu-quota-actions">
          <Show when={p.count > 1}>
            <Pager count={p.count} at={p.at} size={1} move={p.move} />
          </Show>
          <button
            class="icon-btn"
            disabled={p.refreshing}
            onClick={p.refresh}
            aria-label={tr("Refresh all account limits")}
            title={tr("Refresh all account limits")}
          >
            <span class="an-refresh" classList={{ "su-spin": p.refreshing }}>
              <Icon name="refresh-cw" size={14} />
            </span>
          </button>
        </div>
      </Show>
    </div>
  );
}
