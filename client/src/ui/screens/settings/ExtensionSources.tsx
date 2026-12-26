import { Show, createResource, createSignal, onCleanup } from "solid-js";
import { repositoryDetails, type RepositoryDetails } from "../../../extensions/catalogFile";
import { extensionCatalog } from "../../../extensions/extensionCatalog";
import { packages } from "../../../extensions/packages";
import { tr, uiLanguage } from "../../../i18n";
import { platform } from "../../../store/shortcuts";
import { ManagedSource } from "./ManagedSource";
import { Icon } from "../../lib/icons";
import { PublisherKey, RepositoryPanel, SourceFingerprint, repositoryError, type useCatalogFile } from "./CatalogFile";
import "../../styles/extension-sources.css";

type Source = ReturnType<typeof useCatalogFile>;
type Check = NonNullable<RepositoryDetails["checked"]>;

export function CheckHistory(props: { check: Check }) {
  // A local receipt describes a past verification. It never grants access.
  const [now, setNow] = createSignal(Date.now());
  let timer: ReturnType<typeof setTimeout> | undefined;
  function refresh() {
    clearTimeout(timer);
    const current = Date.now();
    setNow(current);
    const next = [props.check.issuedAt, props.check.verifiedAt, props.check.expiresAt]
      .find(seconds => seconds * 1000 > current);
    if (next) timer = setTimeout(refresh, Math.min(2_147_483_647, next * 1000 - current));
  }
  refresh();
  window.addEventListener("focus", refresh);
  document.addEventListener("visibilitychange", refresh);
  onCleanup(() => {
    clearTimeout(timer);
    window.removeEventListener("focus", refresh);
    document.removeEventListener("visibilitychange", refresh);
  });
  const date = (seconds: number) => new Date(seconds * 1000).toLocaleString(uiLanguage(), {
    dateStyle: "medium", timeStyle: "short",
  });
  return <>
    <dl class="es-times">
      <div><dt>{tr("Last successful check")}</dt><dd>{date(props.check.verifiedAt)}</dd></div>
      <div><dt>{tr("Edition expires")}</dt><dd>{date(props.check.expiresAt)}</dd></div>
    </dl>
    <Show when={now() >= props.check.expiresAt * 1000}>
      <p class="es-warning" role="status">{tr("This edition has expired. Open the repository to check for a new one.")}</p>
    </Show>
    <Show when={now() < props.check.verifiedAt * 1000}>
      <p class="es-warning" role="status">{tr("The last check is in the future. Check the computer clock.")}</p>
    </Show>
  </>;
}

function RepositorySummary(props: { source: Source }) {
  const [result, { refetch }] = createResource(async () => {
    try { return { data: await repositoryDetails() }; }
    catch (error) {
      return { error: error === "busy" ? repositoryError(error) : tr("Could not read the local source details. Try again.") };
    }
  });
  const data = () => result()?.data;
  const refusal = () => {
    const failure = props.source.refusal();
    return failure && failure.revision === data()?.saved?.revision ? failure.error : undefined;
  };
  return <article class="es-repository" aria-busy={result.loading}>
    <header>
      <span class="es-icon"><Icon name="hard-drive" size={18} /></span>
      <div><h4>{tr("Local test repository")}</h4>
        <p>{tr("One source per profile for testing packages from %1.", "orbit")}</p>
      </div>
      <button type="button" class="btn small" disabled={result.loading} onClick={() => void refetch()}>
        <Icon name="refresh-cw" size={14} />{tr("Reload local details")}
      </button>
    </header>
    <Show when={!result.loading} fallback={<p role="status">{tr("Reading local details…")}</p>}>
      <Show when={data()} keyed fallback={<p role="alert">{result()?.error}</p>}>{info =>
        <div class="es-state">
          <div class="es-line">
            <strong>{info.saved ? tr("Last accepted edition %1", info.saved.lastAccepted) : tr("No saved source")}</strong>
            <Show when={info.port} fallback={<span>{tr("No local address available")}</span>}>{port =>
              <code dir="ltr">127.0.0.1:{port()}</code>
            }</Show>
          </div>
          <Show when={info.matches === false}>
            <p class="es-warning" role="alert">{tr("The local server points to a different source. Restart the original server or review recovery before replacing it.")}</p>
          </Show>
          <Show when={refusal()}>{message =>
            <p class="es-warning" role="status">{tr("Last attempt failed. %1", message())}</p>
          }</Show>
          <Show when={info.saved} keyed fallback={
            <p>{tr("Start a local test server, open its catalog and compare the fingerprint before saving the source.")}</p>
          }>{saved => <>
            <Show when={info.checked} keyed fallback={<p>{tr("No check time is available for this saved state.")}</p>}>
              {check => <CheckHistory check={check} />}
            </Show>
            <p>{tr("Opening the repository checks it again. Stopping the server or forgetting the source keeps installed packages and their publisher keys.")}</p>
            <details>
              <summary>{tr("Source and verification details")}</summary>
              <SourceFingerprint value={saved.source} saved />
              <Show when={info.publisherKey}>{key => <PublisherKey value={key()} />}</Show>
              <Show when={info.checked}>{check =>
                <div class="ec-key"><span>{tr("Catalog SHA-256")}</span><code dir="ltr">{check().digest}</code></div>
              }</Show>
              <p>{tr("Forgetting removes the local verification history. A new source cannot change who signs updates for installed packages.")}</p>
            </details>
          </>}</Show>
          <footer>
            <button type="button" class="btn small" onClick={() => void props.source.showRepository()}>
              {props.source.file() ? tr("Close catalog and manage source…") :
                info.saved ? tr("Manage source…") : tr("Set up test repository…")}
            </button>
          </footer>
        </div>
      }</Show>
    </Show>
  </article>;
}

export function ExtensionSources(props: { source: Source; browse(view: "bundled" | "file" | "import"): void }) {
  const source = props.source;
  let section!: HTMLElement;
  function back() {
    source.cancelRepository();
    queueMicrotask(() => {
      if (section.isConnected) section.querySelector("h3")?.focus();
    });
  }
  let alive = true;
  onCleanup(() => { alive = false; source.cancelRepository(); });
  return <section class="es-sources" aria-label={tr("Sources")} ref={section}>
    <Show when={!source.repository()} fallback={<RepositoryPanel source={source} opened={() => props.browse("file")} back={back} />}>
      <h3 tabindex="-1">{tr("Catalog sources")}</h3>
      <p>{tr("This page reads local data only. It does not check server availability or install packages.")}</p>
      <article>
        <header>
          <span class="es-icon"><Icon name="box" size={18} /></span>
          <div><h4>{tr("Included with Zerus")}</h4>
            <p>{tr("Offline packages and kits (%1). Updated with the app.", extensionCatalog.length)}</p>
          </div>
          <button type="button" class="btn small" onClick={() => props.browse("bundled")}>{tr("Browse catalog")}</button>
        </header>
      </article>
      <Show when={packages.supported()} fallback={<p>{tr("Open the desktop app to manage local packages.")}</p>}>
        <article>
          <Show when={source.file()} keyed fallback={
            <header>
              <span class="es-icon"><Icon name="file-text" size={18} /></span>
              <div><h4>{tr("Catalog file")}</h4>
                <p>{tr("Open a file once. It will not be added as a saved source.")}</p>
              </div>
              <button type="button" class="btn small" onClick={() => props.browse("import")}>{tr("Import…")}</button>
            </header>
          }>{file =>
            <header>
              <span class="es-icon"><Icon name="file-text" size={18} /></span>
              <div><h4>{tr("Open catalog")} <bdi dir="ltr">{file.namespace}</bdi></h4>
                <p>{file.managedAddress ?? (file.repository ? tr("Local test repository") : file.publisherKey ? tr("Signature verified") :
                  file.release ? tr("Verified against this build") : tr("Unsigned catalog"))}</p>
              </div>
              <button type="button" class="btn small" onClick={() => props.browse("file")}>{tr("Review catalog")}</button>
            </header>
          }</Show>
        </article>
        <Show when={platform === "linux" || platform === "macos"}>
          <ManagedSource hasFile={!!source.file()} changed={() => {
            if (source.file()?.managedAddress) source.open();
          }} loaded={({ config, saved, issue }) => {
            const file = source.file();
            if (file?.managedAddress && (issue || !config?.matches || !saved ||
              config.mirrorId !== file.repositoryProof?.repositoryMirror || config.publisherKey !== file.publisherKey ||
              saved.source !== file.repositoryProof?.repositorySource || saved.lastAccepted !== file.edition?.sequence))
              source.open();
          }} open={async (config, saved) => {
            await source.openManaged(config, saved, () => alive);
            if (alive && source.file()?.managedAddress) props.browse("file");
          }} />
          <RepositorySummary source={source} />
        </Show>
      </Show>
    </Show>
  </section>;
}
