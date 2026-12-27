import { catalogText } from "../../../extensions/extensionCatalog";
import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";
import type { CatalogFile } from "../../../extensions/catalogFile";
import {
  allOffers, offerId, offerState, references, typeLabels, type Availability, type Facets, type Offer,
} from "../../../extensions/catalogStorefront";
import { packages } from "../../../extensions/packages";
import { tr, trNoop } from "../../../i18n";
import { Dropdown } from "../../lib/Dropdown";
import { Icon } from "../../lib/icons";
import { mismatchLabel } from "./PackageCompatibility";
import { permissionLabel } from "./ProfilePackages";
import "../../styles/catalog-storefront.css";

const availability = {
  install: trNoop("Available to install"),
  installed: trNoop("Installed"),
  update: trNoop("Update available"),
  blocked: trNoop("Blocked"),
} satisfies Partial<Record<Availability, string>>;

function Filters(props: { value: Facets; file?: CatalogFile; advanced: boolean; set(value: Facets): void }) {
  const options = (labels: Record<string, string>) =>
    Object.entries(labels).map(([value, name]) => ({ value, label: tr(name) }));
  function filter(key: keyof Facets, label: string, choices: { value: string; label: string }[]) {
    return <div>
      <span>{label}</span>
      <Dropdown aria-label={label} data-facet={key} value={props.value[key]}
        options={[{ value: "", label: tr("All") }, ...choices]}
        onChange={value => props.set({ ...props.value, [key]: value })} />
    </div>;
  }
  return <div class="ec-facets">
    {filter("publisher", tr("Publisher"), [
      { value: "bundled", label: tr("Included with Zerus") },
      ...(props.file ? [{ value: "file", label: tr("Namespace %1", props.file.namespace) }] : []),
    ])}
    {filter("type", tr("Type"), options(typeLabels).filter(option => props.advanced || option.value !== "kit"))}
    {filter("availability", tr("Availability"), options(availability))}
    {filter("compatibility", tr("Compatibility"), options({
      supported: trNoop("Compatible"), unsupported: trNoop("Newer API required"),
    }))}
  </div>;
}

function title(offer: Offer) {
  return "kind" in offer ? catalogText(offer, "title") : offerId(offer);
}

function source(offer: Offer, file?: CatalogFile) {
  if ("kind" in offer) return tr("Included with Zerus");
  if (file?.managedAddress) return file.managedAddress;
  if (file?.repository) return tr("Local test repository");
  if (file?.release) return tr("GitHub example catalog");
  if (file?.example) return tr("Example catalog");
  return file?.publisherKey ? tr("Signed catalog") : tr("Publisher unverified");
}

// Only compare the visible listings. Replacing a catalog, expiring an
// edition or filtering an offer out cannot retain its proof or preview.
function Compare(props: { offers: readonly Offer[]; file?: CatalogFile }) {
  const key = (offer: Offer) => ("kind" in offer ? "bundled:" : "file:") + offerId(offer);
  const [picked, setPicked] = createSignal<string[]>([]);
  const pair = createMemo(() => {
    const all = props.offers;
    const left = all.find(o => key(o) === picked()[0]) ?? all[0];
    const right = all.find(o => o !== left && key(o) === picked()[1]) ?? all.find(o => o !== left)!;
    return [left, right];
  });
  const choose = (index: number, id: string) => {
    const next = pair().map(key);
    if (next[1 - index] === id) next.reverse();
    else next[index] = id;
    setPicked(next);
  };
  return <div class="ec-comparison" role="group" aria-label={tr("Compare extensions")}>
    <For each={[0, 1]}>{index => {
      const offer = () => pair()[index];
      const access = createMemo(() => [...new Set(references(offer()).flatMap(r => r.permissions))]);
      const state = createMemo(() => offerState(offer(), packages.snapshot()));
      const status = () => {
        const current = offer(), { compatible, availability: kind } = state();
        if ("slot" in current) return mismatchLabel(current);
        if (!compatible) return tr("Newer API required");
        return kind === "unknown" ? tr("Package list unavailable") : tr(availability[kind]);
      };
      return <section>
        <Dropdown aria-label={index ? tr("Second extension") : tr("First extension")}
          value={key(offer())} options={props.offers.map(o => ({ value: key(o), label: title(o) }))}
          onChange={id => choose(index, id)} />
        <Show when={offer()} keyed>{item => <>
          <span class="ec-origin">{source(item, props.file)}</span>
          <Show when={"kind" in item && item.description}>{text => <p>{tr(text())}</p>}</Show>
          <strong classList={{ "ec-warning": state().availability === "blocked", "ec-unknown": state().availability === "unknown" }}>{status()}</strong>
          <Show when={access().length}>
            <h4>{tr("Permissions")}</h4>
            <ul><For each={access()}>{permission => <li>{permissionLabel(permission)}</li>}</For></ul>
          </Show>
          <For each={references(item)}>{ref => <bdi dir="ltr">{ref.id} {ref.version}</bdi>}</For>
          <Show when={"slot" in item && item.version}>{version => <bdi dir="ltr">{version()}</bdi>}</Show>
        </>}</Show>
      </section>;
    }}</For>
  </div>;
}

export function CatalogStorefront(props: {
  advanced: boolean;
  offers: readonly Offer[]; total: number; file?: CatalogFile;
  filters: Facets; set(value: Facets): void; clearSearch(): void;
}) {
  const [expanded, setExpanded] = createSignal(false);
  const [comparing, setComparing] = createSignal(false);
  createEffect(on([() => props.file, () => props.advanced], () => setComparing(false)));
  const count = () => Object.values(props.filters).filter(Boolean).length;
  return <div class="ec-storefront">
    <div class="ec-store-tools">
      <button type="button" class="btn small" aria-expanded={expanded()} onClick={() => setExpanded(!expanded())}>
        <Icon name="list-filter" size={15} />{count() ? tr("Filters (%1)", count()) : tr("Filters")}
      </button>
      <Show when={props.advanced && props.offers.length > 1}>
        <button type="button" class="btn small" aria-expanded={comparing()} onClick={() => setComparing(!comparing())}>
          <Icon name="git-compare-arrows" size={15} />{tr("Compare")}
        </button>
      </Show>
      <Show when={count()}>
        <span role="status">{tr("Showing %1 of %2", props.offers.length, props.total)}</span>
        <button type="button" class="btn small" onClick={() => props.set(allOffers)}>{tr("Reset filters")}</button>
      </Show>
    </div>
    <Show when={expanded()}><Filters file={props.file} value={props.filters} set={props.set} advanced={props.advanced} /></Show>
    <Show when={!props.offers.length && props.total}>
      <div class="ec-no-results" role="status">
        <p>{tr("No extensions match these filters. Try another type or publisher.")}</p>
        <button type="button" class="btn small" onClick={() => { props.set(allOffers); props.clearSearch(); }}>
          {tr("Clear filters")}
        </button>
      </div>
    </Show>
    <Show when={props.offers.length > 1 && comparing()}><Compare offers={props.offers} file={props.file} /></Show>
  </div>;
}
