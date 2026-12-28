import { For, Show, createMemo, createSignal, onCleanup, lazy, Suspense } from "solid-js";
import { windowLayer, setWindowLayer } from "../../../store/windowLayer";
import { columnSize, defaultPageWidth, pageWidths } from "../../components/CenteredPage";
import { workspaceWidths } from "../../../extensions/workspacePages";
import { motionReduced } from "../../motion";
import { Icon } from "../../lib/icons";
import { setContentScale, toast } from "../../../store/ui";
import { activityDetails, previewColumn, setActivityDetails } from "../../sessions/Activity";
import { flag, num, setSetting, settingsLoaded, text } from "../../../store/settings";
import { appearanceFor, chooseSkin, chooseTheme, chosenSkin, skin, skinList, skins, systemLight, theme, type Theme } from "../../../skin/runtime";
import type { ResolvedSkin } from "../../../skin/skin";
import { Group, Row, SectionHead, Select, Slider, Check, Actions, ToggleRow } from "./ui";
import { tr, trNoop } from "../../../i18n";

// Settings > Appearance (tray/src/SettingsPage.h:46-95, UiLanguage.h,
// ContentScale.h, ActivityWidth.h, WindowLayer.cpp), with the client's skins
// and Overview width from the approved mockup
// (design/webui/src/screens/settings/Appearance.tsx).

/** A token of a skin, following {group.token} references. */
export function tok(s: ResolvedSkin, group: string, key: string, depth = 0): string {
  const v = s.tokens[group]?.[key];
  if (typeof v !== "string") return "transparent";
  const ref = /^\{([a-z]+)\.([a-z0-9-]+)\}$/.exec(v);
  return ref && depth < 4 ? tok(s, ref[1], ref[2], depth + 1) : v;
}
const num0 = (s: ResolvedSkin, group: string, key: string) => Number(s.tokens[group]?.[key] ?? 0);

const VARIANT_TEXT: Record<string, Record<string, string>> = {
  "status-badge": { pill: trNoop("Pill status badges"), dot: trNoop("Dot status badges") },
  "agent-mark": { chip: trNoop("Agent chips"), glyph: trNoop("Agent glyphs") },
  "tree-lines": { lines: trNoop("Tree lines"), indent: trNoop("Indented subagents") },
  "attention-edge": { bar: trNoop("Attention bar"), tint: trNoop("Attention tint") },
  rail: { icons: trNoop("Icon rail"), labeled: trNoop("Labeled rail") },
  "sessions-pane": { left: trNoop("Sessions on the left"), right: trNoop("Sessions on the right") },
  inspector: { docked: trNoop("Side panel docked"), collapsed: trNoop("Side panel collapsed") },
  "activity-column": { centered: trNoop("Centered Activity"), full: trNoop("Full-width Activity") },
};

/** Variants that differ from the base skin, as a short readable list. */
export function variantSummary(s: ResolvedSkin): string {
  const base = skins[0];
  const parts: string[] = [];
  for (const [k, v] of Object.entries(s.components)) if ((base.components as Record<string, string>)[k] !== v) parts.push(VARIANT_TEXT[k]?.[v] ? tr(VARIANT_TEXT[k][v]) : `${k}: ${v}`);
  for (const [k, v] of Object.entries(s.layout)) if ((base.layout as Record<string, string>)[k] !== v) parts.push(VARIANT_TEXT[k]?.[v] ? tr(VARIANT_TEXT[k][v]) : `${k}: ${v}`);
  return parts.length ? parts.join(", ") : tr("Standard components and layout");
}

/** A miniature of the workspace painted only with the skin's own tokens. */
export function SkinPreview(props: { skin: ResolvedSkin }) {
  const s = () => props.skin;
  const c = (k: string) => tok(s(), "color", k);
  const r = () => `${Math.max(2, num0(s(), "radius", "card") * 0.6)}px`;
  return (
    <div class="skin-prev" aria-hidden="true" style={{ background: c("page"), "border-color": c("divider") }}>
      <div class="skp-rail" style={{ background: c("pane"), "border-color": c("divider") }}>
        <i style={{ background: c("accent") }} /><i style={{ background: c("muted") }} /><i style={{ background: c("muted") }} />
      </div>
      <div class="skp-list" style={{ background: c("pane"), "border-color": c("divider") }}>
        <For each={["status-working", "status-attention", "status-error"] as const}>
          {(st, i) => (
            <div class="skp-card" style={{ background: i() === 0 ? c("card-selected") : "transparent", "border-color": i() === 0 ? c("card-selected-border") : "transparent", "border-radius": r() }}>
              <span class="skp-dot" style={{ background: c(st) }} />
              <span class="skp-line" style={{ background: c("text-2"), width: `${64 - i() * 12}%` }} />
            </div>
          )}
        </For>
      </div>
      <div class="skp-detail" style={{ background: c("surface"), "border-color": c("divider"), "border-radius": r() }}>
        <span class="skp-bubble" style={{ background: c("bubble"), "border-radius": r() }} />
        <span class="skp-msg" style={{ background: c("tile"), "border-color": c("accent"), "border-radius": r() }}>
          <span class="skp-line" style={{ background: c("text-3"), width: "80%" }} />
          <span class="skp-line" style={{ background: c("text-3"), width: "55%" }} />
        </span>
        <span class="skp-btn" style={{ background: c("accent"), "border-radius": r() }} />
        <span class="skp-font" style={{ color: c("text"), "font-family": (s().tokens.font?.ui as string[] | undefined)?.map((f) => `"${f}"`).join(", ") }}>Aa</span>
      </div>
    </div>
  );
}

function SkinCard(props: { skin: ResolvedSkin }) {
  const s = () => props.skin;
  const chosen = () => chosenSkin(s().appearance) === s().id;
  const active = () => skin().id === s().id;
  const builtIn = () => skins.some((b) => b.id === s().id);
  const swatches = ["accent", "status-background", "violet", "warn", "danger", "info"];
  const pick = () => {
    if (!chooseSkin(s().id)) toast(s().name, s().appearance === "dark" ? tr("Used when your system appearance is dark.") : tr("Used when your system appearance is light."));
  };
  return (
    <button class="skin-card" classList={{ chosen: chosen(), active: active() }} aria-pressed={chosen()} onClick={pick}
      title={`${s().name}: ${variantSummary(s())}`}>
      <SkinPreview skin={s()} />
      <span class="skin-meta">
        <span class="skin-name ell">{s().name}</span>
        <Show when={active()} fallback={<Show when={chosen()}><span class="chip">{s().appearance === "dark" ? tr("For dark appearance") : tr("For light appearance")}</span></Show>}>
          <span class="chip skin-inuse"><Icon name="check" size={11} />{tr("In use")}</span>
        </Show>
      </span>
      <span class="skin-swatches">
        <For each={swatches}>{(k) => <i style={{ background: tok(s(), "color", k) }} />}</For>
        <span class="skin-origin">{builtIn() ? "Built-in" : "Imported"}</span>
      </span>
      <span class="skin-variants ell">{variantSummary(s())}</span>
    </button>
  );
}

/**
 * A slider's setting: live while dragging, previewed after 150 ms as Qt does
 * for content scale and Activity width, stored once it settles. A drag that
 * ends where it started stores nothing and returns to the stored value.
 */
function liveSetting(key: string, preview?: (value: number | undefined) => void) {
  const [live, setLive] = createSignal<number | undefined>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stop = () => { if (timer !== undefined) clearTimeout(timer); timer = undefined; };
  const clear = () => { stop(); setLive(undefined); preview?.(undefined); };
  onCleanup(clear);
  return {
    value: () => live() ?? num(key),
    input: (v: number) => {
      setLive(v);
      stop();
      if (preview) timer = setTimeout(() => preview(v), 150);
    },
    commit: (v: number) => { stop(); setLive(undefined); void setSetting(key, v); preview?.(undefined); },
    // After release a change event may still come: let it store first.
    end: () => setTimeout(() => { if (live() !== undefined) clear(); }, 0),
  };
}

function PageWidth(props: { page: keyof typeof pageWidths; slider: string; full: string; hint?: string; reset?: string }) {
  const keys = pageWidths[props.page];
  const width = liveSetting(keys.width);
  const reset = props.reset ?? trNoop("Reset to 1200 px");
  return (
    <Row label={keys.label} wide hint={props.hint}>
      <div class="col" style={{ gap: "8px", "align-items": "stretch" }}>
        <Slider label={props.slider} resetLabel={reset} value={width.value()}
          min={columnSize.min} max={columnSize.max} step={20} defaultValue={defaultPageWidth(props.page)} format={(v) => `${v} px`}
          disabled={flag(keys.full)} onInput={width.input} onCommit={width.commit} onEnd={width.end} />
        <Check label={props.full} checked={flag(keys.full)} onChange={(v) => void setSetting(keys.full, v)} />
      </div>
    </Row>
  );
}

const SkinImportDialog=lazy(()=>import("./SkinImportDialog"));

export function AppearanceSection() {
  const systemOnly = () => motionReduced() && !flag("workspace/reduceMotion");
  const [importOrigin,setImportOrigin]=createSignal<HTMLElement>();
  const openFolder=async()=>{try{await (await import("../../../skin/user")).openSkinsFolder();}catch(error){(await import("../../../store/actions")).notify("error",String(error),true);}};
  const dark = createMemo(() => skinList().filter((s) => s.appearance === "dark"));
  const light = createMemo(() => skinList().filter((s) => s.appearance === "light"));
  const scale = liveSetting("workspace/contentScale", (v) => setContentScale(v ?? num("workspace/contentScale")));
  const activity = liveSetting("workspace/activityWidth", previewColumn);
  const appearanceHint = (a: "dark" | "light") =>
    theme() === "system" ? (systemLight() === (a === "light") ? tr("In use with your system appearance") : a === "dark" ? tr("Used when your system appearance is dark") : tr("Used when your system appearance is light"))
      : theme() === a ? tr("In use") : a === "dark" ? tr("Used with the Dark theme") : tr("Used with the Light theme");
  return (
    <>
      <SectionHead title={trNoop("Appearance")} />
      <Group anchor="interface" title={trNoop("Language and window")}>
        <Row label={trNoop("Interface language")} for="set-lang" hint={<>{tr("Restart Zerus to apply the interface language. Agent sessions keep running.")}<Show when={text("workspace/language") === "ru"}><br />{tr("Russian is a preview. Untranslated text stays in English.")}</Show></>}>
          <Select id="set-lang" value={text("workspace/language")} disabled={!settingsLoaded()} onChange={(v) => void setSetting("workspace/language", v)}
            options={[{ value: "en", label: trNoop("English") }, { value: "ru", label: trNoop("Russian (preview)") }]} />
        </Row>
        <Row label={trNoop("Window")} hint={windowLayer().hint}>
          <Check label={trNoop("Keep Zerus above other windows")} checked={windowLayer().on} disabled={!windowLayer().supported}
            onChange={(v) => void setWindowLayer(v)} />
        </Row>
      </Group>
      <Group anchor="theme" title={trNoop("Theme and skins")}>
        <Row label={trNoop("Theme")} for="set-theme" hint={trNoop("System mode switches between your light and dark skins.")}>
          <Select id="set-theme" value={theme()} onChange={(v) => chooseTheme(v as Theme)}
            options={[{ value: "system", label: trNoop("Follow system appearance") }, { value: "dark", label: trNoop("Dark") }, { value: "light", label: trNoop("Light") }]} />
        </Row>
        <div class="set-row stack">
          <div class="set-row-text">
            <span class="set-label">{tr("Skin")}</span>
            <div class="set-hint">{tr("Skins define colors, fonts, spacing and motion. They contain no code.")}</div>
          </div>
          <div class="skin-groups">
            <For each={[["dark", dark()], ["light", light()]] as const}>
              {([a, list]) => (
                <div class="skin-group" role="group" aria-labelledby={`skin-group-${a}`} classList={{ idle: appearanceFor(theme(), systemLight()) !== a }}>
                  <div class="skin-group-head"><span class="eyebrow" id={`skin-group-${a}`}>{a === "dark" ? tr("Dark") : tr("Light")}</span><span class="dim">{appearanceHint(a)}</span></div>
                  <div class="skin-grid"><For each={list}>{(s) => <SkinCard skin={s} />}</For></div>
                </div>
              )}
            </For>
          </div>
          <Actions><button class="btn" onClick={event=>setImportOrigin(event.currentTarget)}><Icon name="download" size={14}/>{tr("Import skin…")}</button><button class="btn" onClick={()=>void openFolder()}><Icon name="folder-open" size={14}/>{tr("Open skins folder")}</button></Actions>
        </div>
      </Group>
      <Show when={importOrigin()}>{origin=><Suspense><SkinImportDialog origin={origin()} close={()=>setImportOrigin(undefined)}/></Suspense>}</Show>
      <Group anchor="layout" title={trNoop("Scale and width")}>
        <Row label={trNoop("Content scale")} wide hint={trNoop("Adjusts Activity, the message field and Terminal from 75% to 200%. The session list and the side panel keep their size.")}>
          <Slider label={trNoop("Content scale")} resetLabel={trNoop("Reset to 100%")} value={Math.round(scale.value() * 100)} min={75} max={200} step={5} defaultValue={100} format={(v) => `${v}%`}
            onInput={(v) => scale.input(v / 100)} onCommit={(v) => scale.commit(v / 100)} onEnd={scale.end} />
        </Row>
        <Row label={trNoop("Activity width")} wide hint={trNoop("The column scales with the text. Drag its edges in Activity to resize it, or double-click to restore 900 px.")}>
          <div class="col" style={{ gap: "8px", "align-items": "stretch" }}>
            <Slider label={trNoop("Maximum Activity width")} resetLabel={trNoop("Reset to 900 px")} value={activity.value()} min={480} max={2400} step={10} defaultValue={900} format={(v) => `${v} px`}
              disabled={flag("workspace/activityFullWidth")} onInput={activity.input} onCommit={activity.commit} onEnd={activity.end} />
            <Check label={trNoop("Full-width Activity")} checked={flag("workspace/activityFullWidth")} onChange={(v) => void setSetting("workspace/activityFullWidth", v)} />
          </div>
        </Row>
        <PageWidth page="overview" slider={trNoop("Default Overview width")} full={trNoop("Full-width Overview")}
          hint={trNoop("Drag the edges in Overview to resize it. Double-click an edge to return to this width.")} />
        <PageWidth page="analytics" slider={trNoop("Default Analytics width")} full={trNoop("Full-width Analytics")} />
        <For each={workspaceWidths}>{item => <Show when={item.visible()}>
          <PageWidth page={item.page} slider={item.slider} full={item.full} reset={item.reset} />
        </Show>}</For>
      </Group>
      <Group anchor="activity" title={trNoop("Activity and usage")}>
        <Row label={trNoop("Activity display")} hint={trNoop("Show tool activity and collapsed reasoning alongside messages.")}>
          <Check label={trNoop("Detailed output")} checked={activityDetails()} onChange={setActivityDetails} />
        </Row>
        <Row label={trNoop("Usage limit indicator")} for="set-usage" hint={trNoop("Compares usage with elapsed time and warns if the quota may run out before reset.")}>
          <Select id="set-usage" value={text("workspace/usageIndicator")} onChange={(v) => void setSetting("workspace/usageIndicator", v)}
            options={[{ value: "rails", label: trNoop("Usage and elapsed time bars") }, { value: "marker", label: trNoop("Pace marker") }, { value: "marker-countdown", label: trNoop("Pace marker and reset countdown") }]} />
        </Row>
      </Group>
      <Group anchor="motion" title={trNoop("Motion")}>
        <ToggleRow label={trNoop("Reduce motion")} checked={flag("workspace/reduceMotion")} onChange={on => void setSetting("workspace/reduceMotion", on)}
          hint={<>
            {tr("Stops looping animations and opens panels and menus without motion.")}
            <Show when={systemOnly()}><br />{tr("The system asks for reduced motion, so Zerus reduces it whatever this setting says.")}</Show>
          </>} />
        <ToggleRow label={trNoop("Animate working sessions")} checked={flag("workspace/animateActivity")} onChange={on => void setSetting("workspace/animateActivity", on)}
          hint={motionReduced() ? tr("Reduce motion is on, so working sessions hold still.") : undefined} />
      </Group>
    </>
  );
}
