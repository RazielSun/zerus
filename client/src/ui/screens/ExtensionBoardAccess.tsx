import { For, Show, createResource, createSignal, onCleanup } from "solid-js";
import {
  boardMembers, boardRights, validBoardToken,
  type AccessChange, type BoardCredential, type BoardMember, type BoardPage, type BoardProvider,
} from "../../extensions/boards";
import { tr } from "../../i18n";
import { Dropdown } from "../lib/Dropdown";

const label = (role: BoardMember["role"]) => role === "lead" ? tr("Lead") : tr("Member");

function Issued(props: { credential: BoardCredential; dismiss(): void }) {
  const [revealed, reveal] = createSignal(false);
  return <section class="xb-issued">
    <strong>{label(props.credential.role)}</strong>
    <code dir="ltr">{props.credential.memberId}</code>
    <p>{tr("Save this token securely. Zerus cannot show it again after you close this panel.")}</p>
    <Show when={revealed()}>
      <code class="xb-secret" dir="ltr">{props.credential.token}</code>
    </Show>
    <button class="btn" type="button" onClick={() => reveal(!revealed())}>
      {revealed() ? tr("Hide token") : tr("Reveal token")}
    </button>
    <button class="btn primary" type="button" onClick={props.dismiss}>{tr("Done")}</button>
  </section>;
}

export function BoardAccessPanel(props: {
  provider: BoardProvider; page: BoardPage; token?: string; locked: boolean; linked: boolean;
  enter(token?: string): void;
  change(input: AccessChange): Promise<BoardCredential | undefined>;
}) {
  const [issued, setIssued] = createSignal<BoardCredential>();
  const [confirmed, confirm] = createSignal(false);
  const [revoke, setRevoke] = createSignal<string>();
  const [role, setRole] = createSignal<BoardMember["role"]>("member");
  const lead = () => boardRights(props.page).lead;
  const [members] = createResource(
    () => !props.linked && !issued() && props.page.protected && lead() ? props.page.revision : false,
    revision => boardMembers(props.provider, revision, props.token).catch(() => undefined),
  );
  let input: HTMLInputElement | undefined;
  const [ready, setReady] = createSignal(false);
  onCleanup(() => { if (input) input.value = ""; });
  // Unlike task text this input deliberately bypasses edit and draft history.
  const enter = () => {
    const value = input?.value.trim();
    if (!input || !validBoardToken(value) || props.locked) return;
    input.value = "";
    props.enter(value);
  };
  return <div class="xb-form">
    <Show keyed when={issued()} fallback={<>
      <Show when={!props.linked && lead()}>
        <Show when={props.page.protected} fallback={<>
          <p>{tr("Protect this board to require a token for CLI access. This window keeps owner access. Protection cannot be undone.")}</p>
          <label class="xb-confirm">
            <input type="checkbox" checked={confirmed()} onChange={event => confirm(event.currentTarget.checked)} />
            {tr("Require roles for this board")}
          </label>
          <button type="button" class="btn primary" disabled={!confirmed() || props.locked}
            onClick={async () => setIssued(await props.change({ action: "protect" }))}>{tr("Protect board")}</button>
        </>}>
          <p>{tr("Leads manage access and review work. Members can start and report only their own assigned tasks.")}</p>
          <Dropdown class="field" aria-label={tr("Role")} value={role()}
            options={[{ value: "member", label: tr("Member") }, { value: "lead", label: tr("Lead") }]}
            onChange={value => setRole(value === "lead" ? "lead" : "member")} />
          <button class="btn primary" type="button" disabled={props.locked}
            onClick={async () => setIssued(await props.change({ action: "grant", role: role() }))}>{tr("Issue token")}</button>
          <h3>{tr("Active tokens")}</h3>
          <Show when={!members.loading} fallback={<p>{tr("Loading…")}</p>}>
            <Show when={members()} fallback={<p>{tr("Could not load access. Refresh the board.")}</p>}>{list =>
              <For each={list()} fallback={<p>{tr("No active tokens")}</p>}>{member =>
                <div class="xb-member">
                  <div class="xb-line">
                    <b>{label(member.role)}</b>
                    <Show when={member.memberId !== props.page.actor}>
                      <button class="btn ghost" type="button" disabled={props.locked}
                        onClick={() => setRevoke(revoke() === member.memberId ? undefined : member.memberId)}>
                        {revoke() === member.memberId ? tr("Cancel") : tr("Revoke")}
                      </button>
                    </Show>
                  </div>
                  <code dir="ltr">{member.memberId}</code>
                  <Show when={revoke() === member.memberId}>
                    <button class="btn solid-danger" type="button" disabled={props.locked}
                      onClick={async () => {
                        await props.change({ action: "revoke", memberId: member.memberId });
                        setRevoke(undefined);
                      }}>{tr("Confirm revocation")}</button>
                  </Show>
                </div>
              }</For>
            }</Show>
          </Show>
        </Show>
      </Show>
      <Show when={props.page.protected}>
        <h3>{tr("Use a board token")}</h3>
        <p>{tr("This token is kept in memory only until you leave this view.")}</p>
        <input ref={input} class="field" type="password" maxlength={64} autocomplete="off" spellcheck={false}
          aria-label={tr("Board token")} onInput={event => setReady(validBoardToken(event.currentTarget.value.trim()))} />
        <button type="button" class="btn" disabled={!ready() || props.locked} onClick={enter}>{tr("Use token")}</button>
      </Show>
    </>}>{credential => <Issued credential={credential} dismiss={() => setIssued(undefined)} />}</Show>
  </div>;
}
