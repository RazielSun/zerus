import { expect, it } from "vitest";
import html from "../../../index.html?raw";

const fs = (await import(/* @vite-ignore */ ["node", "fs"].join(":"))) as {
  readFileSync(path: URL, encoding: "utf8"): string;
};

it("orders cascade layers before shared component CSS can load ahead of base.css", () => {
  // Vite can emit SessionPicker.css before the entry stylesheet. The first
  // layer declaration wins, even when later sheets declare the full order.
  const base = fs.readFileSync(new URL("./base.css", import.meta.url), "utf8");
  const order = (text: string) => text.match(/@layer\s+([^;{]+);/)?.[1].split(",").map(s => s.trim());
  const beforeImports = html.split(/<link\b[^>]*\bstylesheet\b|<script\b/i, 1)[0];
  const firstStyle = beforeImports.match(/<style>([\s\S]*?)<\/style>/)?.[1] ?? "";
  expect(order(base)).toBeDefined();
  expect(order(firstStyle)).toEqual(order(base));
});
