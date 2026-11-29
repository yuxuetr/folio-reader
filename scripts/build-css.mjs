#!/usr/bin/env node
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const dioxusUiRoot = process.env.DIOXUS_UI_ROOT || resolve(process.env.HOME || "", "arch/dioxus-ui");
const req = createRequire(resolve(dioxusUiRoot, "package.json"));
const { compile } = req("@tailwindcss/node");
const { Scanner } = req("@tailwindcss/oxide");

const input = readFileSync(resolve(root, "assets/dioxus-shadcn.css"), "utf8");
const compiler = await compile(input, { base: dioxusUiRoot, onDependency: () => {} });
const scanner = new Scanner({
  sources: [{ base: resolve(root, "src"), pattern: "**/*", negated: false }],
});
const css = compiler.build(scanner.scan());
const outputPath = resolve(root, "assets/tailwind.css");
writeFileSync(outputPath, css.endsWith("\n") ? css : `${css}\n`);
console.log(`compiled ${outputPath} (${css.length} bytes)`);
