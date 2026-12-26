import { createMemo, For, Show } from "solid-js";
import type { Report } from "../../extensions/retainedActivity";
import type { ActivityBreakdown } from "../../extensions/activityBreakdown";
import { activityDisplayNames } from "../../extensions/inspectorSlots";
import { tr, uiLanguage } from "../../i18n";

export function ToolOutcomes(props: { successful: number; failed: number }) {
  const percent = createMemo(() => new Intl.NumberFormat(uiLanguage(), {
    style: "percent", minimumFractionDigits: 1, maximumFractionDigits: 1,
  }));
  const rate = () => {
    const total = props.successful + props.failed;
    return total ? percent().format(Math.round(props.failed * 1000 / total) / 1000) : tr("No data");
  };
  return <dl class="ipkg-counts ipkg-outcomes tabular">
    <div><dt>{tr(activityDisplayNames.percentage)}</dt><dd>{rate()}</dd></div>
    <div><dt>{tr("Successful tool calls")}</dt><dd>{props.successful}</dd></div>
    <div><dt>{tr("Failed tool calls")}</dt><dd>{props.failed}</dd></div>
  </dl>;
}

export function ActivityCounts(props: { value: Omit<ActivityBreakdown, "truncated">; saved?: boolean }) {
  return <dl class="ipkg-counts ipkg-activity-counts tabular" classList={{ "ipkg-saved": props.saved }}>
    <div><dt>{tr("Prompts")}</dt><dd>{props.value.prompts}</dd></div>
    <div><dt>{tr("Replies")}</dt><dd>{props.value.replies}</dd></div>
    <div><dt>{tr("Tool events")}</dt><dd>{props.value.tools}</dd></div>
    <div><dt>{tr("Other events")}</dt><dd>{props.value.other}</dd></div>
  </dl>;
}

export function RetainedCounts(props: { totals: Report; kind: "breakdown" | "groups" }) {
  return <>
    <Show when={props.kind === "groups" && props.totals.outcomes}>{outcomes => <>
      <ToolOutcomes successful={outcomes().successful} failed={outcomes().failed} />
      <div class="ipkg-window">{tr("Other eligible events excluded from the rate: %1", props.totals.ungrouped ?? 0)}</div>
    </>}</Show>
    <Show when={props.kind === "groups" && !props.totals.outcomes && props.totals.groups}>{groups =>
      <dl class="ipkg-groups tabular">
        <For each={Object.entries(groups())}>{([key, count]) =>
          <div><dt><bdi>{key}</bdi></dt><dd class="ipkg-group-value">{count}</dd></div>
        }</For>
        <div><dt>{tr("Ungrouped")}</dt><dd>{props.totals.ungrouped}</dd></div>
      </dl>
    }</Show>
    <Show when={props.kind === "breakdown" && props.totals.breakdown}>{value =>
      <ActivityCounts value={value()} />
    }</Show>
    <Show when={props.totals.excluded > 0}><div class="ipkg-window">{tr("Inherited entries excluded: %1", props.totals.excluded)}</div></Show>
    <Show when={props.totals.partial}><div class="warn">
      {tr("Incomplete counts. Invalid entries: %1, too large: %2", props.totals.malformed, props.totals.oversized)}
    </div></Show>
  </>;
}
