import { createSignal, onMount, Show } from "solid-js";
import { inTauri } from "../../../bridge";
import { tr, trNoop } from "../../../i18n";
import { Icon } from "../../lib/icons";
import type { Status as UsageStatus } from "../../usage/report";
import { policy } from "../../usage/api";
import { openSettings } from "./sections";
import { Actions, Check, Group, NumberField, Row, Select, Status } from "./ui";
import { Question } from "./Analytics";
import { formatDataSize } from "./files-size";

/** Local only. The CLI revalidates the policy epoch inside the transaction.
 * A failed delivery is never replayed, even after a successful refresh. */
export function UsageStorage() {
  const [view, setView] = createSignal<UsageStatus>();
  const [busy, setBusy] = createSignal(false),
    [error, setError] = createSignal(false);
  const [enabled, setEnabled] = createSignal(false),
    [days, setDays] = createSignal(14),
    [limit, setLimit] = createSignal(64);
  const [review, setReview] = createSignal<"configure" | "clear">();
  const refresh = async (request: object = { action: "status" }) => {
    if (!inTauri() || busy()) return;
    setBusy(true);
    try {
      const data = await policy(request);
      setView(data);
      setDays(data.days);
      setEnabled(data.enabled);
      setLimit(data.mib);
      setError(false);
    } catch {
      setError(true);
      setView(undefined);
    } finally {
      setBusy(false);
    }
  };
  onMount(() => void refresh());
  const changed = () => view()?.enabled !== enabled() || view()?.days !== days() || view()?.mib !== limit();
  const answer = async (yes: boolean) => {
    const action = review(),
      epoch = view()?.epoch;
    setReview(undefined);
    if (!yes || !action || !epoch) return;
    const values = action === "configure" ? { enabled: enabled(), days: days(), mib: limit() } : {};
    await refresh({ action, epoch, confirm: true, ...values });
  };
  return (
    <Group
      title={trNoop("Token usage")}
      aside={
        <button
          type="button"
          class="icon-btn"
          disabled={busy()}
          title={tr("Refresh")}
          aria-label={tr("Refresh")}
          onClick={() => void refresh()}
        >
          <Icon name="refresh-cw" size={14} />
        </button>
      }
    >
      <Show when={view()}>
        {(v) => (
          <>
            <Row label={trNoop("Local analytics database")}>
              <span class="tabular">{formatDataSize(v().bytes)}</span>
            </Row>
            <Row label={trNoop("Daily aggregate retention")}>
              <span class="tabular">{v().daily ? tr("%n days", v().retention) : "—"}</span>
            </Row>
            <Row label={trNoop("Detailed observations")}>
              <span class="tabular">{v().entries.toLocaleString()}</span>
            </Row>
            <Show
              when={v().daily}
              fallback={
                <Status kind="muted">{tr("Enable private analytics before collecting detailed token usage.")}</Status>
              }
            >
              <Check
                label={trNoop("Collect token usage by profile and session")}
                checked={enabled()}
                onChange={setEnabled}
                disabled={busy()}
              />
              <Row label={trNoop("Detail retention")}>
                <NumberField
                  value={days()}
                  min={1}
                  max={Math.min(30, v().retention)}
                  suffix="days"
                  label={trNoop("Detail retention")}
                  disabled={busy()}
                  onChange={setDays}
                />
              </Row>
              <Row label={trNoop("Detail budget")}>
                <Select
                  value={String(limit())}
                  options={[
                    { value: "16", label: trNoop("16 MiB") },
                    { value: "32", label: trNoop("32 MiB") },
                    { value: "64", label: trNoop("64 MiB") },
                  ]}
                  label={trNoop("Detail budget")}
                  onChange={(n) => setLimit(+n)}
                  disabled={busy()}
                />
              </Row>
            </Show>
            <Actions>
              <button class="btn" onClick={() => openSettings("analytics")}>
                {tr("Private analytics")}
              </button>
              <Show when={v().daily}>
                <button disabled={busy() || !changed()} class="btn primary" onClick={() => setReview("configure")}>
                  {tr("Apply")}
                </button>
              </Show>
              <button disabled={busy() || !v().entries} class="btn danger" onClick={() => setReview("clear")}>
                <Icon name="trash" size={14} />
                {tr("Clear detail…")}
              </button>
            </Actions>
          </>
        )}
      </Show>
      <Show when={error()}>
        <Status kind="error">{tr("Token usage unavailable. Check hgs and refresh.")}</Status>
      </Show>
      <Show when={review()}>
        {(kind) => (
          <Question
            title={kind() === "clear" ? tr("Clear local token usage?") : tr("Apply token usage settings?")}
            text={
              kind() === "clear"
                ? tr("Remove %1 detailed observations from this computer. Daily summaries and conversations are kept.",
                    view()?.entries || 0,
                  )
                : tr("Keep up to %1 days of detail with a %2 MiB budget. Older observations may be deleted. Collection links token counts, times and reported model versions to pseudonymous profile and session IDs on this computer. Turning it off keeps retained detail.",
                    days(),
                    limit(),
                  )
            }
            yes={kind() === "clear" ? tr("Clear detail") : tr("Apply")}
            answer={answer}
          />
        )}
      </Show>
    </Group>
  );
}
