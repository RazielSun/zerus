import type { JSX } from "solid-js";
import { sessionsWidth } from "../../store/ui";
import { ResizeHandle } from "./ResizeHandle";
import "../styles/catalog-layout.css";

export function CatalogSidebar(props: { children: JSX.Element; class?: string; label?: string; ref?: (el: HTMLElement) => void }) {
  return <section ref={props.ref} aria-label={props.label} class={"catalog-sidebar " + (props.class ?? "")}
    style={{ "--pane-w": sessionsWidth() + "px" }}>
    {props.children}
    <ResizeHandle catalog />
  </section>;
}
