// @vitest-environment happy-dom
import { chooseDropdown, dropdownOptions } from "../../perf/dropdown";
import { afterEach, expect, it } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import generatedSchema from "../../../core/src/teams/fixtures/catalog-editor-schema.json";
import builtinCatalog from "../../../../crates/team-plan/fixtures/catalog-builtin.json";
import { TeamCatalogEditor } from "./TeamCatalogEditor";
import { createCatalogEditor, type CatalogSnapshot } from "../../store/catalogEditor";
// Hand-authored schema/transport fixture for rendering; production kernel
// schema and native writer controls live in the Rust suites.
const fixture: CatalogSnapshot = { revision: "r1", person: {}, catalog: {}, builtin: { roles: [{ id: "developer", name: "Developer", prompt: "Instructions", agent: "claude" }], pipelines: [{ id: "reviewed", name: "Reviewed" }], templates: [{ id: "bugfix", name: "Bugfix" }] }, schema_fields: {
  roles: [{ name: "name", label: "Name", type: "text" }, { name: "prompt", label: "Prompt", type: "multiline" }, { name: "agent", label: "Agent", type: "choice", options: ["claude","kimi"] }],
  pipelines: [{ name: "name", label: "Name", type: "text" }], templates: [{ name: "name", label: "Name", type: "text" }],
} };
let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); document.body.replaceChildren(); });
const tick = async () => { await Promise.resolve(); await Promise.resolve(); };
it("renders supported tabs, prompt, edit and save with no unsupported controls", async () => {
  const editor=createCatalogEditor({ async load(){return fixture;},async validate(v){return v;},async importFile(){return null;},async import(v){return v as typeof fixture.person;},async exportFile(){return true;},async save(v){return {outcome:"done",request_id:v.request_id,revision:"r2"};},async receipt(id){return {outcome:"uncertain",request_id:id};} });
  const host=document.createElement("div"); document.body.append(host);
  dispose=render(() => createComponent(TeamCatalogEditor,{editor}),host); await tick();
  expect([...host.querySelectorAll('[role="tab"]')].map(x=>x.textContent)).toEqual(["Roles","Pipelines","Templates"]);
  expect(host.querySelector("textarea")?.value).toBe("Instructions");
  expect(host.textContent).not.toMatch(/Designer|Folder policy|Skills|Messaging/);
  const name=host.querySelector('input:not([type])') as HTMLInputElement;
  // The first input is search; role Name is the next one.
  const field=host.querySelector('.cat-field input') as HTMLInputElement;
  field.value="Builder";field.dispatchEvent(new Event("input",{bubbles:true}));await tick();
  expect(editor.dirty()).toBe(true); expect(name).toBeDefined();
  const save=[...host.querySelectorAll("button")].find(b=>b.textContent==="Save catalog")!;
  expect(save.disabled).toBe(false);save.click();await tick();await tick();expect(editor.dirty()).toBe(false);
});
it("uncertain save shows Check result and disables editing", async () => {
  const editor=createCatalogEditor({async load(){return fixture;},async validate(v){return v;},async importFile(){return null;},async import(v){return v as typeof fixture.person;},async exportFile(){return true;},async save(v){return {outcome:"uncertain",request_id:v.request_id};},async receipt(id){return {outcome:"uncertain",request_id:id};}});
  await editor.load();editor.replace({planning_rules:["mine"]});await editor.save();
  const host=document.createElement("div");document.body.append(host);dispose=render(()=>createComponent(TeamCatalogEditor,{editor}),host);await tick();
  expect(host.textContent).toContain("Check result");expect((host.querySelector("fieldset.cat-form") as HTMLFieldSetElement).disabled).toBe(true);
});

it("renders the kernel schema's pipeline, lead, roster and settings controls", async () => {
  const full: CatalogSnapshot={...fixture,builtin:builtinCatalog,catalog:builtinCatalog,schema_fields:generatedSchema};
  const editor=createCatalogEditor({async load(){return full;},async validate(v){return v;},async importFile(){return null;},async import(v){return v as typeof fixture.person;},async exportFile(){return true;},async save(v){return {outcome:"done",request_id:v.request_id,revision:"r2"};},async receipt(id){return {outcome:"uncertain",request_id:id};}});
  const host=document.createElement("div");document.body.append(host);dispose=render(()=>createComponent(TeamCatalogEditor,{editor}),host);await tick();
  const tabs=[...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')];tabs[1].click();await tick();
  expect(host.textContent).toContain("Implementer");expect(host.textContent).toContain("Maximum rounds");expect(host.querySelector("select")).toBeNull();expect(host.querySelectorAll('[role="combobox"]').length).toBeGreaterThan(0);
  tabs[2].click();await tick();expect(host.textContent).toContain("Lead rules");expect(host.textContent).toContain("Roster");expect(host.textContent).toContain("Maximum open questions");
  expect([...host.querySelectorAll("label")].some(x=>x.textContent==="About")).toBe(false);
});
it("reveals a newly added role even when the catalog list was filtered", async()=>{
  const editor=createCatalogEditor({async load(){return fixture;},async validate(v){return v;},async importFile(){return null;},async import(v){return v as typeof fixture.person;},async exportFile(){return true;},async save(v){return {outcome:"done",request_id:v.request_id,revision:"r2"};},async receipt(id){return {outcome:"uncertain",request_id:id};}});
  const host=document.createElement("div");document.body.append(host);dispose=render(()=>createComponent(TeamCatalogEditor,{editor}),host);await tick();
  const search=host.querySelector('.cat-list input') as HTMLInputElement;search.value="Developer";search.dispatchEvent(new Event("input",{bubbles:true}));
  (host.querySelector('.cat-add') as HTMLButtonElement).click();await tick();
  expect(host.querySelector('.cat-item-head b')?.textContent).toBe("New item");expect((host.querySelector(".cat-list input") as HTMLInputElement).value).toBe("");
});

async function openCatalog() {
  const unexpected = async (): Promise<never> => { throw Error("Unexpected native action"); };
  const editor = createCatalogEditor({
    async load() { return { ...fixture, builtin: builtinCatalog, catalog: builtinCatalog, schema_fields: generatedSchema }; },
    validate: unexpected, import: unexpected, importFile: unexpected, exportFile: unexpected,
    save: unexpected, receipt: unexpected,
  });
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(TeamCatalogEditor, { editor }), host); await tick();
  const field = (name: string) => host.querySelector<HTMLInputElement>(`[data-field="${name}"] input`)!;
  const trigger = (name: string) => host.querySelector<HTMLButtonElement>(`[role="combobox"][aria-label="${name}"]`)!;
  const button = (text: string) => [...host.querySelectorAll("button")].find(b => b.textContent === text)!;
  return { host, editor, field, trigger, button };
}
function typeInto(input: HTMLInputElement, text: string) {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

it("keeps the filtered identity, caret and rows when a rename ceases to match", async () => {
  const { host, editor, field, trigger, button } = await openCatalog();
  const search = host.querySelector<HTMLInputElement>(".cat-search input")!;
  typeInto(search, "Tester");
  const row = host.querySelector(".cat-row")!;
  const name = field("name");
  name.focus();
  typeInto(name, "Quality");
  name.setSelectionRange(3, 3);
  expect(field("name")).toBe(name);
  expect(document.activeElement).toBe(name);
  expect(name.selectionStart).toBe(3);
  expect(host.querySelector(".cat-row")).toBe(row);
  expect(row.textContent).toContain("Quality");
  expect(button("Save catalog").disabled).toBe(false);
  expect(editor.working().roles).toEqual([expect.objectContaining({ id: "tester", name: "Quality" })]);
  typeInto(search, "Reviewer");
  expect(field("name").value).toBe("Reviewer");
  button("Pipelines").click();
  expect(host.querySelector<HTMLInputElement>(".cat-search input")!.value).toBe("");
  expect(trigger("Implementer").value).toBe("developer");
  expect(dropdownOptions(trigger("Role"))).toContainEqual({ value: "tester", label: "Quality (tester)" });
});

it("retains the account field and only writes an ID in named mode", async () => {
  const { field, trigger, editor, button } = await openCatalog();
  const id = field("account"), mode = trigger("Account choice");
  expect(mode.closest("label")).toBeNull();
  expect(id.disabled).toBe(true);
  chooseDropdown(mode, "named");
  expect(field("account")).toBe(id);
  expect(id.disabled).toBe(false);
  typeInto(id, "example-account");
  expect(editor.working().roles![0].account).toEqual({ mode: "named", account: "example-account" });
  chooseDropdown(mode, "freest");
  expect(field("account").value).toBe("");
  expect(field("account").disabled).toBe(true);
  expect(editor.working().roles![0].account).toEqual({ mode: "freest" });
  button("Restore default").click();
  expect(editor.confirmation()).toMatchObject({ kind: "restore", id: "developer" });
  editor.cancel();
  expect(editor.working().roles).toHaveLength(1);
});

it("round-trips an unresolved reference and writes a chosen ID, including across stage moves", async () => {
  const { host, trigger, editor, button } = await openCatalog();
  editor.setItem("roles", "developer", { ...builtinCatalog.roles[0], pipeline: "imported" });
  expect(trigger("Pipeline").textContent).toBe("imported");
  chooseDropdown(trigger("Pipeline"), "reviewed");
  expect(editor.working().roles![0].pipeline).toBe("reviewed");
  button("Pipelines").click();
  const role = trigger("Role");
  chooseDropdown(role, "developer");
  chooseDropdown(trigger("Kind"), "test");
  host.querySelector<HTMLButtonElement>('[aria-label="Move down"]')!.click();
  expect(editor.working().pipelines![0].stages).toEqual([builtinCatalog.pipelines[0].stages![1], { kind: "test", role: "developer" }]);
  expect(host.querySelector("select")).toBeNull();
});

it("restores a built-in without leaving a phantom change or replacing a different row", async () => {
  const { host, field, editor, button } = await openCatalog();
  const name = field("name");
  typeInto(name, name.value);
  expect(editor.dirty()).toBe(false);
  typeInto(name, "Temporary");
  typeInto(name, "Developer");
  expect(editor.working().roles).toBeUndefined();
  expect(editor.dirty()).toBe(false);
  typeInto(name, "Change just this role");
  button("Restore default").click();
  editor.confirm();
  expect(field("name").value).toBe("Developer");
  expect(editor.dirty()).toBe(false);
  host.querySelector<HTMLButtonElement>(".cat-add")!.click();
  expect(field("name").value).toBe("New item");
  button("Delete").click();
  expect(editor.confirmation()).toMatchObject({ kind: "delete", id: "new-1" });
  editor.confirm();
  expect(field("name").value).toBe("Developer");
  expect(editor.dirty()).toBe(false);
});

it("resets a rejected edit to the private draft instead of showing unsavable text", async () => {
  const { editor, field, host } = await openCatalog();
  editor.replace({ planning_rules: ["x".repeat(239_100)] });
  typeInto(field("name"), "x".repeat(1500));
  expect(host.querySelector('[role="status"]')?.textContent).toContain("size limit");
  expect(field("name").value).toBe("Developer");
  expect(editor.working().roles).toBeUndefined();
});

it("navigates the section tabs with arrows and preserves the draft across sections", async () => {
  const { host, field } = await openCatalog();
  typeInto(field("name"), "New name");
  const tabs = host.querySelectorAll<HTMLButtonElement>('[role="tab"]');
  const press = (key: string) => host.querySelector('[aria-selected="true"]')!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  press("ArrowLeft");
  expect(document.activeElement).toBe(tabs[2]);
  expect(field("name").value).toBe(builtinCatalog.templates[0].name);
  press("Home");
  expect(document.activeElement).toBe(tabs[0]);
  expect(field("name").value).toBe("New name");
});
