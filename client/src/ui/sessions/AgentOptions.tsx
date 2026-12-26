import { For, Show } from "solid-js";
import { tr } from "../../i18n";
import type { NewSessionState } from "../../store/newSession";
import { trText } from "../../text";
import { Icon } from "../lib/icons";
import { LaunchPanel } from "./LaunchPanel";
import type { AgentOptions } from "../../types";
import { Dropdown } from "../lib/Dropdown";

export function speedLabel(speed: string) {
  return speed === "fast" ? tr("Fast") : speed === "ultrafast" ? tr("Ultrafast") : tr("Standard");
}

export function SpeedField(props: {
  id: string; options: string[]; value: string; fallback?: string;
  disabled?: boolean; onChange(value: string): void;
}) {
  const choices = () => [
    ...(props.fallback ? [{ value: "", label: props.fallback }] : []),
    ...props.options.map(value => ({ value, label: speedLabel(value) })),
  ];
  return <Show when={props.options.length}>
    <div class="form-row">
      <label for={props.id}>{tr("Speed")}</label>
      <Dropdown id={props.id} class="field" data-keys="select" aria-label={tr("Speed")}
        disabled={props.disabled} value={props.value} onChange={props.onChange} options={choices()} />
    </div>
    <Show when={props.value === "fast" || props.value === "ultrafast"}>
      <div class="form-row"><span/><span class="hint">{tr("Faster responses use more of your usage allowance.")}</span></div>
    </Show>
  </Show>;
}

function description(flag: string) {
  switch (flag) {
    case "--search": return tr("Live web search");
    case "--no-alt-screen": return tr("Keep terminal scrollback");
    case "--no-daemon": return tr("Run without the Codex daemon");
    case "--strict-config": return tr("Reject unknown configuration keys");
    case "--verbose": return tr("Show verbose output");
    case "--no-chrome": return tr("Disable Chrome integration");
    case "--plan": return tr("Start in plan mode");
    default: return "";
  }
}

type ArgumentProps = {
  options?: string[]; selected: string[]; disabled?: boolean; onChange(values: string[]): void;
};

export function NativeArguments(props: ArgumentProps) {
  return <Show when={props.options?.length}>
    <div class="form-row top">
      <span/>
      <details class="agent-options">
        <summary>{tr("Advanced")} <span class="muted">{tr("Native arguments")} ({props.selected.length})</span></summary>
        <ArgumentChecks {...props} />
      </details>
    </div>
  </Show>;
}

function ArgumentChecks(props: ArgumentProps) {
  return <For each={props.options}>{flag =>
    <label><input type="checkbox" data-keys="check" checked={props.selected.includes(flag)}
      disabled={props.disabled} onChange={e => props.onChange(props.options!.filter(v =>
        v === flag ? e.currentTarget.checked : props.selected.includes(v)))}/>
      <code>{flag}</code> <span class="muted">{description(flag)}</span></label>
  }</For>;
}

type LaunchProps = {
  state(): NewSessionState; disabled: boolean; onChange(next: AgentOptions): void;
};

// An explicit speed or effort needs an explicit model. Empty native arguments
// turn off inherited flags, while omission restores the account's defaults.
function launchFields(props: LaunchProps) {
  const catalog = () => props.state().launchCatalog;
  const value = () => props.state().launchOptions;
  const defaults = () => catalog()?.defaults;
  const inherited = () => defaults()?.model || catalog()?.provider_defaults.model || "";
  const model = () => value().model || inherited();
  const selected = () => catalog()?.models.find(row => row.id === model());
  const effort = () => value().model ? value().effort : defaults()?.effort ?? "";
  const speed = () => value().model ? value().speed : defaults()?.speed ?? "";
  const change = (patch: Partial<AgentOptions>) => props.onChange({ ...value(), ...patch });
  return { catalog, value, defaults, inherited, model, selected, effort, speed, change };
}

export function LaunchOptions(props: LaunchProps) {
  const { catalog, value, inherited, model, selected, effort, speed, change } = launchFields(props);
  return <Show when={props.state().agent === "codex" && catalog()?.models.length}>
    <div class="form-row ns-model-pair">
      <label for="ns-codex-model">{tr("Model")}</label>
      <Dropdown id="ns-codex-model" class="field" data-keys="select" disabled={props.disabled} title={model()}
        value={value().model} onChange={id => change({ model:id, effort:"", speed:"" })}
        options={[{ value:"", textValue: inherited() ? tr("Account default (%1)", inherited()) : tr("Account default"),
          label: () => <><Show when={inherited()}><span class="ell">{inherited()}</span></Show>
            <span classList={{ "ns-inherited": !!inherited() }}>{tr("Account default")}</span></> },
          ...(catalog()?.models ?? []).map(row => ({ value: row.id, label: row.label }))]} />
      <Show when={selected()?.effort_options.length}>
        <label for="ns-codex-effort">{tr("Effort")}</label>
        <Dropdown id="ns-codex-effort" class="field" data-keys="select" disabled={props.disabled}
          value={effort()} onChange={v => change({ model:model(), effort:v, speed:speed() })}
          options={[{ value:"", label:tr("Provider default") }, ...(selected()?.effort_options ?? []).map(value => ({value, label:value}))]}/>
      </Show>
    </div>
  </Show>;
}

export function LaunchAdvanced(props: LaunchProps & { open: boolean; toggle(open: boolean): void; setTerminal(value: boolean): void }) {
  const { catalog, defaults, inherited, model, selected, effort, speed, value, change } = launchFields(props);
  const s = props.state;
  const codex = () => s().agent === "codex";
  const args = () => defaults()?.native_arguments ?? [];
  const checked = () => value().native_arguments ?? args();
  const terminal = () => !!s().form?.open_terminal_enabled && s().openTerminal;
  const extras = () => (checked().length || Number(value().native_arguments != null)) + Number(terminal());
  const fast = () => speed() === "fast" || speed() === "ultrafast";
  const summary = () => [codex() && speed() ? speedLabel(speed()) : "",
    extras() ? "+" + extras() : ""].filter(Boolean).join(" ");
  const title = () => [tr("Advanced"), ...checked(), terminal() ? tr("Open terminal window") : ""].filter(Boolean).join(", ");
  const defaultSpeed = () => model() === inherited() ? defaults()?.speed ?? "" : "";
  const reset = () => {
    if (catalog()) change({ speed: value().model ? defaultSpeed() : "", native_arguments: undefined });
    if (terminal()) props.setTerminal(false);
  };
  let button!: HTMLButtonElement;
  const close = () => { props.toggle(false); button.focus({ preventScroll: true }); };
  return <>
    <button id="ns-advanced" ref={button} type="button" aria-haspopup="dialog" aria-controls="ns-advanced-panel" aria-expanded={props.open}
      class="ns-advanced" title={title()} disabled={props.disabled} onClick={() => props.toggle(!props.open)}>
      <Icon name="settings" size={15} />{tr("Advanced")}
      <Show when={summary()}><span classList={{ fast: fast() }}>
        <Show when={fast()}><Icon name="zap" size={13} /></Show>{summary()}
      </span></Show>
    </button>
    <Show when={props.open}>
      <LaunchPanel id="ns-advanced-panel" label={tr("Advanced")} anchor={button} onClose={() => props.toggle(false)}>
        <div class="row ns-advanced-head">
          <strong class="grow">{tr("Advanced")}</strong>
          <Show when={terminal() || (catalog() && (value().native_arguments != null || speed() !== defaultSpeed()))}>
            <button type="button" class="ns-reset" disabled={props.disabled} onClick={reset}>{tr("Reset to defaults")}</button>
          </Show>
          <button type="button" class="icon-btn" aria-label={tr("Close")} onClick={close}><Icon name="x" size={16} /></button>
        </div>
        <Show when={codex()}>
          <Show when={!selected() && catalog()?.models.some(row => row.speed_options?.length)}>
            <div class="hint">{tr("Choose a model to see available speeds.")}</div>
          </Show>
          <SpeedField id="ns-speed" options={selected()?.speed_options ?? []} value={speed()}
            fallback={tr("Provider default")} disabled={props.disabled}
            onChange={v => change({ model:model(), effort:effort(), speed:v })}/>
        </Show>
        <Show when={catalog()?.native_argument_options?.length}>
          <div class="agent-options" role="group" aria-label={tr("Native arguments")}>
            <span class="muted">{tr("Native arguments")}</span>
            <ArgumentChecks options={catalog()?.native_argument_options} disabled={props.disabled} selected={checked()}
              onChange={values => change({ native_arguments: JSON.stringify(values) === JSON.stringify(args()) ? undefined : values })} />
          </div>
        </Show>
        <label class="check ns-terminal" title={s().form?.open_terminal_tooltip ? trText(s().form!.open_terminal_tooltip) : undefined}>
          <input type="checkbox" checked={s().openTerminal} disabled={props.disabled || !s().form?.open_terminal_enabled}
            onChange={e => props.setTerminal(e.currentTarget.checked)} />
          {tr("Open terminal window")}
        </label>
      </LaunchPanel>
    </Show>
  </>;
}
