import { For, Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { inTauri } from "../../../bridge";
import { DailyRange } from "./DailyRange";
import { UsageStorage, PolicyNumber, validNumber } from "./UsageStorage";
import { AgentTile } from "../../sessions/SessionCard";
import { agentKind } from "../../../store/catalog";
import { MachineLabel } from "../../components/MachineLabel";
import { providers } from "../../usage/report";
import { Icon } from "../../lib/icons";
import { Actions, Check, Group, Lines, Row, Select, Status, Table } from "./ui";
import { tr, trNoop } from "../../../i18n";
import {
  PROVIDERS,
  coverageText,
  defaultRange,
  detailText,
  displayRoute,
  measure,
  overviewText,
  pageText,
  voiceText,
  type Report,
  type Row as Bucket,
} from "./analytics-text";

// A single core controller owns daily reads, policy epochs and confirmations.
// Only Storage requests changes. Reports can include configured SSH routes.
interface View {
  status: string;
  busy: boolean;
  mutating: boolean;
  can_refresh: boolean;
  can_export: boolean;
  can_change_local: boolean;
  peers: string[];
  peer_limit: boolean;
  selection: string;
  from: string | null;
  through: string | null;
  local: { enabled: boolean; retention_days: number; epoch: string; reads: number } | null;
  report: Report | null;
  purge_pending: boolean;
  shorten_pending: number | null;
}
interface Rows {
  rows: Bucket[];
  offset: number;
  total: number;
}

const AGE_MS = 60_000;
const key = (r: Bucket) => `${r.date}|${r.route}|${r.provider}|${r.producer}`;

export function AnalyticsSection(props: { tab?: "tokens" | "activity" | "reliability" | "voice"; selection?: string }) {
  const storage = !props.tab;
  const selection = () => props.selection ?? "";
  const range = defaultRange(Date.now());
  const [view, setView] = createSignal<View | undefined>();
  const [from, setFrom] = createSignal(range.from);
  const [through, setThrough] = createSignal(range.through);
  const [provider, setProvider] = createSignal("");
  const [offset, setOffset] = createSignal(0);
  const [rows, setRows] = createSignal<Rows | undefined>();
  const [selected, setSelected] = createSignal<string | undefined>();
  const [enabled, setEnabled] = createSignal(false);
  const [retention, setRetention] = createSignal("90");
  const [review, setReview] = createSignal<string | undefined>();
  // A call that failed outright; the status line says why until the next view.
  const [failure, setFailure] = createSignal<string | undefined>();
  let localReads = 0;
  const [policyEpoch, setPolicyEpoch] = createSignal("loading");

  let seq = 0,
    gone = false,
    queued = false;
  const current = (v: View) => v.selection === selection() && v.from === from() && v.through === through();
  const readRows = () => {
    const serial = ++seq;
    if (storage || !report()) return;
    invoke<Rows>("analytics_rows", { provider: provider(), offset: offset() }).then(
      (page) => {
        if (gone || serial !== seq) return;
        setRows(page);
        if (page.offset !== offset()) setOffset(page.offset);
        // Qt clears the detail whenever it draws the rows.
        setSelected(undefined);
      },
      (error) => {
        if (serial === seq) setFailure(String(error));
      },
    );
  };
  const failed = (error: unknown) => setFailure(String(error));
  const apply = (next: View) => {
    if (gone) return;
    setFailure(undefined);
    setView(next);
    if (queued && !next.busy && !next.mutating) {
      queued = false;
      refresh();
      return;
    }
    if (!current(next)) {
      setRows(undefined);
      ++seq;
      return;
    }
    if (next.local && next.local.reads !== localReads) {
      localReads = next.local.reads;
      setPolicyEpoch(next.local.epoch);
      setEnabled(next.local.enabled);
      setRetention(String(next.local.retention_days));
    }
    readRows();
  };
  const fetchView = () => {
    void invoke<View>("analytics_view").then(apply, failed);
  };
  // The clicks that may open a question, still on their way.
  let changing: Promise<unknown> = Promise.resolve();
  const change = <T,>(call: Promise<T>) => {
    changing = Promise.all([changing, call.catch(() => {})]);
    return call;
  };
  const refresh = () => {
    if (gone || !inTauri()) return;
    if (view()?.busy || view()?.mutating) {
      queued = true;
      return;
    }
    queued = false;
    setRows(undefined);
    ++seq;
    setOffset(0);
    void invoke<View>("analytics_refresh", { selection: selection(), from: from(), through: through() }).then(
      (next) => {
        if (!current(next) && next.busy) queued = true;
        apply(next);
      },
      failed,
    );
  };

  onMount(() => {
    if (!inTauri()) return;
    let stop: (() => void) | undefined;
    // Once listening, the view is read again: an answer that came before
    // would otherwise wait for the next one.
    listen<{ refresh: boolean }>("analytics-changed", (e) => {
      // The last rendered view can still be mutating. Read the completion
      // before deciding whether a new summary can start.
      if (e.payload.refresh) queued = true;
      fetchView();
    }).then(
      (off) => {
        if (gone) off();
        else {
          stop = off;
          fetchView();
        }
      },
      () => {},
    );
    if (storage) {
      void invoke<View>("analytics_configure_answer", { confirm: false })
        .then(() => invoke<View>("analytics_purge", { confirm: false }))
        .then(refresh, refresh);
    } else refresh();
    const timer = setInterval(() => {
      if (!view()?.busy) void invoke<View>("analytics_age").then(apply, failed);
    }, AGE_MS);
    onCleanup(() => {
      gone = true;
      stop?.();
      clearInterval(timer);
      // Whatever the last view showed, once the clicks still on their way
      // have answered: a question asked meanwhile is cancelled too, and a
      // cancel with none open does nothing.
      if (storage)
        void changing
          .then(() =>
            Promise.all([
              invoke("analytics_configure_answer", { confirm: false }),
              invoke("analytics_purge", { confirm: false }),
            ]),
          )
          .catch(() => {});
    });
  });
  createEffect(
    on(
      [provider, offset],
      () => {
        if (inTauri() && view()?.report) readRows();
      },
      { defer: true },
    ),
  );

  createEffect(on(selection, () => refresh(), { defer: true }));
  const report = () => (view() && current(view()!) ? (view()?.report ?? undefined) : undefined);
  const detail = () => rows()?.rows.find((r) => key(r) === selected());
  const page = () => rows() ?? { rows: [], offset: 0, total: 0 };
  const metrics = () =>
    props.tab === "reliability"
      ? [
          ["turn_interrupted", trNoop("Interrupted turns")],
          ["delivery_failed", trNoop("Failed deliveries")],
          ["recovery_attempt", trNoop("Recovery attempts")],
          ["recovery_succeeded", trNoop("Recovered")],
        ]
      : [
          ["turn_completed", trNoop("Completed turns")],
          ["work_ms", trNoop("Work")],
          ["approval_wait_ms", trNoop("Approval wait")],
          ["input_wait_ms", trNoop("Input wait")],
        ];
  const voice = [
    ["submitted", trNoop("Submitted")],
    ["completed", trNoop("Completed")],
    ["failed", trNoop("Failed")],
    ["audio_ms", trNoop("Accepted audio")],
    ["queue_ms", trNoop("Total queue time")],
    ["processing_ms", trNoop("Total processing time")],
  ];
  const providerName = (id: string) => providers[id] || tr("Other");
  // Checked at the click (Qt's fresh(m_local)) and pinned to the epoch of
  // this computer's read; a shorter retention is asked first
  // (shorten_pending), and the status says why a click does nothing.
  const applyLocal = () => {
    void change(invoke<View>("analytics_configure", { enabled: enabled(), retentionDays: +retention() })).then(
      apply,
      failed,
    );
  };
  // A question's answer; one that failed asks again (the page still
  // holds its question).
  const answer = (command: string) => (yes: boolean) =>
    invoke<View>(command, { confirm: yes }).then(apply, (error) => {
      failed(error);
      throw error;
    });
  const openReview = () => {
    void invoke<string | null>("analytics_review").then((text) => {
      if (text) setReview(text);
    }, failed);
  };
  const metric = (totals: Record<string, number>, key:string) => key in totals ? measure(totals,key) : "—";
  const working = () => !!view()?.busy || !!view()?.mutating;

  return (
    <>
      <Show when={!storage}>
        <div class="tu-line tu-heading an-heading">
          <h3>
            {props.tab === "activity"
              ? tr("Daily agent work")
              : props.tab === "voice"
                ? tr("Voice on processing computers")
                : tr("Reliability")}
          </h3>
          <div class="tu-inline tu-period">
            <DailyRange
              from={from()}
              through={through()}
              apply={(a, b) => {
                setFrom(a);
                setThrough(b);
                refresh();
              }}
            />
            <button type="button" class="icon-btn" disabled={working()} onClick={refresh} aria-label={tr("Refresh")}>
              <Icon name="refresh-cw" size={16} />
            </button>
            <button
              type="button"
              class="icon-btn"
              disabled={!view()?.can_export || !report()}
              onClick={openReview}
              title={tr("Review aggregate diagnostics…")}
              aria-label={tr("Review aggregate diagnostics…")}
            >
              <Icon name="file-text" size={16} />
            </button>
          </div>
        </div>
        <Show when={failure() || working() || !report()}>
          <Status kind={failure() ? "error" : "muted"}>
            {failure() || (working() ? tr("Reading…") : tr("No current read available."))}
          </Status>
        </Show>
        <Show when={report()}>
          {(r) => (
            <>
              <Show
                when={props.tab !== "voice"}
                fallback={
                  <Group>
                    <Table
                      class="an-table"
                      label={trNoop("Voice")}
                      rows={r().voice}
                      rowKey={(v) => v.route}
                      empty={tr("No observations")}
                      columns={[
                        {
                          key: "machine",
                          label: trNoop("Computer"),
                          render: (v) => (
                            <>
                              <MachineLabel alias={displayRoute(v.route)} />
                              {v.read && !v.read.current ? tr(" (last known)") : ""}
                            </>
                          ),
                        },
                        ...voice.map(([key, label]) => ({
                          key,
                          label,
                          class: "num",
                          render: (v: Report["voice"][number]) => (v.read ? metric(v.read.totals.counters, key) : "—"),
                        })),
                      ]}
                    />
                    <For each={r().voice}>
                      {(v) => (
                        <details>
                          <summary>
                            <MachineLabel alias={displayRoute(v.route)} />
                          </summary>
                          <Lines text={voiceText(v)} />
                        </details>
                      )}
                    </For>
                  </Group>
                }
              >
                <div class="tu-box">
                  <div class="tu-kpis">
                    <For each={metrics()}>
                      {([k, label]) => (
                        <div class="tu-metric">
                          <span>{tr(label)}</span>
                          <b>{metric(r().totals, k)}</b>
                        </div>
                      )}
                    </For>
                  </div>
                </div>
                <Group
                  title={trNoop("By provider")}
                  aside={
                    <Select
                      value={provider()}
                      label={trNoop("Provider")}
                      onChange={(v) => {
                        setProvider(v);
                        setOffset(0);
                      }}
                      options={[
                        { value: "", label: tr("All providers") },
                        ...PROVIDERS.map((p) => ({ value: p, label: providerName(p) })),
                      ]}
                    />
                  }
                >
                  <div class="an-split">
                    <Table
                      class="an-table"
                      label={trNoop("Daily agent work")}
                      rows={page().rows}
                      rowKey={key}
                      selected={selected()}
                      onSelect={setSelected}
                      empty={
                        <span class="muted">{view()?.busy ? tr("Reading…") : tr("No current read available.")}</span>
                      }
                      columns={[
                        { key: "day", label: trNoop("UTC day"), class: "tabular", render: (r) => r.date },
                        {
                          key: "computer",
                          label: trNoop("Computer"),
                          render: (r) => (
                            <>
                              <MachineLabel alias={displayRoute(r.route)} />
                              {r.current ? "" : tr(" (last known)")}
                            </>
                          ),
                        },
                        {
                          key: "provider",
                          label: trNoop("Provider"),
                          render: (r) => (
                            <span class="tu-inline">
                              <Show when={r.provider !== "other"}>
                                <AgentTile agent={agentKind(r.provider)} size={18} />
                              </Show>
                              {providerName(r.provider)}
                            </span>
                          ),
                        },
                        { key: "producer", label: trNoop("Producer"), render: (r) => r.producer },
                        ...metrics().map(([key, label]) => ({
                          key,
                          label,
                          class: "num",
                          render: (r: Bucket) => metric(r.counters, key),
                        })),
                      ]}
                    />
                    <Show when={detail()}>
                      {(r) => (
                        <aside class="an-detail">
                          <Lines text={detailText(r())} />
                        </aside>
                      )}
                    </Show>
                  </div>
                  <Actions>
                    <button
                      type="button"
                      class="btn small"
                      disabled={page().offset === 0}
                      onClick={() => setOffset(Math.max(0, page().offset - 50))}
                    >
                      <Icon name="chevron-left" size={12} />
                      {tr("Previous")}
                    </button>
                    <button
                      type="button"
                      class="btn small"
                      disabled={page().offset + page().rows.length >= page().total}
                      onClick={() => setOffset(page().offset + 50)}
                    >
                      {tr("Next")}
                      <Icon name="chevron-right" size={12} />
                    </button>
                    <span class="muted tabular">{pageText(page().offset, page().rows.length, page().total)}</span>
                  </Actions>
                </Group>
              </Show>
              <details class="an-read">
                <summary>
                  {tr("Coverage")}{" "}
                  <span class="tu-count">
                    {r().present}/{r().routes}
                  </span>
                </summary>
                <Lines class="an-overview" text={overviewText(r())} />
                <div class="an-coverage">
                  <Show when={r().peer_limit}>
                    <Lines
                      class="an-cov"
                      text={tr(
                        "This view includes at most 32 configured computers. Additional configured routes are omitted.",
                      )}
                    />
                  </Show>
                  <For each={r().missing}>
                    {(m) => <Lines class="an-cov stale" text={displayRoute(m.route) + " " + m.error} />}
                  </For>
                  <For each={r().computers}>
                    {(c) => <Lines class={c.current ? "an-cov" : "an-cov stale"} text={coverageText(c)} />}
                  </For>
                </div>
              </details>
            </>
          )}
        </Show>
      </Show>
      <Show when={storage}>
        <Group
          title={trNoop("Analytics")}
          aside={
            <button type="button" class="icon-btn" disabled={working()} onClick={refresh} aria-label={tr("Refresh")}>
              <Icon name="refresh-cw" size={14} />
            </button>
          }
        >
          <Show when={failure() || (!working() && !view()?.can_change_local && view()?.status)}>
            {(text) => <Status kind="muted">{text()}</Status>}
          </Show>
          <Check
            label={trNoop("Collect content-free agent analytics")}
            checked={enabled()}
            disabled={!view()?.can_change_local}
            onChange={setEnabled}
          />
          <Row label={trNoop("Daily aggregate retention")}>
            <PolicyNumber
              value={retention()}
              max={90}
              suffix={tr("days")}
              label={tr("Daily aggregate retention")}
              disabled={!view()?.can_change_local}
              onChange={setRetention}
            />
          </Row>
          <Actions>
            <button
              type="button"
              class="btn primary"
              disabled={
                !view()?.can_change_local ||
                !validNumber(retention(), 90) ||
                (enabled() === view()?.local?.enabled && +retention() === view()?.local?.retention_days)
              }
              onClick={applyLocal}
            >
              {tr("Apply locally")}
            </button>
            <button
              type="button"
              class="btn danger"
              disabled={!view()?.can_change_local}
              onClick={() => void change(invoke<View>("analytics_purge_check")).then(apply, failed)}
            >
              <Icon name="trash" size={13} />
              {tr("Purge local history…")}
            </button>
          </Actions>
        </Group>
        <Show keyed when={policyEpoch()}>
          {(_epoch) => <UsageStorage changed={refresh} />}
        </Show>
        <Show when={view()?.shorten_pending}>
          {(days) => (
            <Question
              title={tr("Shorten local analytics history?")}
              yes={tr("Shorten retention")}
              text={tr(
                "Keep only the latest %1 UTC days of agent analytics on this computer. Older daily aggregates and older token detail will be deleted. Speech statistics and durable delivery receipts are unaffected.",
                days(),
              )}
              answer={answer("analytics_configure_answer")}
            />
          )}
        </Show>
        <Show when={view()?.purge_pending}>
          <Question
            title={tr("Purge local agent analytics?")}
            yes={tr("Purge local history")}
            text={tr(
              "Permanently delete all retained agent analytics on this computer. Speech statistics, other computers and durable delivery receipts are unaffected. Collection keeps its current enabled/disabled setting.",
            )}
            answer={answer("analytics_purge")}
          />
        </Show>
      </Show>
      <Show when={review()}>
        {(text) => (
          <Review
            text={text()}
            close={(save) => {
              setReview(undefined);
              // Cancel keeps nothing to save; only Save file… writes, after its own dialog.
              void invoke(save ? "analytics_save_review" : "analytics_review_cancel").catch(failed);
            }}
          />
        )}
      </Show>
    </>
  );
}

/** A destructive question: the action, or Cancel (the default). An answer
 *  that could not be delivered asks again. */
export function Question(props: {
  title: string;
  text: string;
  yes: string;
  answer: (yes: boolean) => Promise<unknown>;
}) {
  let dialog: HTMLDialogElement | undefined;
  const answer = (yes: boolean) => {
    if (dialog?.open) dialog.close();
    props.answer(yes).catch(() => {
      if (dialog?.isConnected && !dialog.open) dialog.showModal();
    });
  };
  onCleanup(() => {
    if (dialog?.open) dialog.close();
  });
  return (
    <dialog
      class="dlg"
      ref={(el) => {
        dialog = el;
        queueMicrotask(() => el.showModal());
      }}
      aria-labelledby="analytics-question-title"
      onCancel={(e) => {
        e.preventDefault();
        answer(false);
      }}
    >
      <div class="dlg-head">
        <h2 id="analytics-question-title">{props.title}</h2>
      </div>
      <div class="dlg-body">{props.text}</div>
      <div class="dlg-foot">
        <span class="spacer" />
        <button type="button" class="btn danger" onClick={() => answer(true)}>
          {props.yes}
        </button>
        <button type="button" class="btn primary" autofocus onClick={() => answer(false)}>
          {tr("Cancel")}
        </button>
      </div>
    </dialog>
  );
}

/** Review aggregate diagnostics: the exact text Save file… saves. */
function Review(props: { text: string; close: (save: boolean) => void }) {
  let dialog: HTMLDialogElement | undefined;
  const close = (save: boolean) => {
    if (dialog?.open) dialog.close();
    props.close(save);
  };
  onCleanup(() => {
    if (dialog?.open) dialog.close();
  });
  return (
    <dialog
      class="dlg wide"
      ref={(el) => {
        dialog = el;
        queueMicrotask(() => el.showModal());
      }}
      aria-labelledby="analytics-review-title"
      onCancel={(e) => {
        e.preventDefault();
        close(false);
      }}
    >
      <div class="dlg-head">
        <h2 id="analytics-review-title">{tr("Review aggregate diagnostics")}</h2>
      </div>
      <div class="dlg-body">
        {tr(
          "Review these aggregate fields before saving a local JSON file. Computer numbers are anonymous within this file. This export includes no logs, message content, account details or native identifiers, and is never uploaded automatically.",
        )}
        <pre class="an-json" aria-label={tr("Aggregate diagnostics")}>
          {props.text}
        </pre>
      </div>
      <div class="dlg-foot">
        <span class="spacer" />
        <button type="button" class="btn" onClick={() => close(true)}>
          {tr("Save file…")}
        </button>
        <button type="button" class="btn primary" autofocus onClick={() => close(false)}>
          {tr("Cancel")}
        </button>
      </div>
    </dialog>
  );
}
