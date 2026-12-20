import { build } from "esbuild";
import { readFileSync as read, writeFileSync } from "node:fs";
const result = await build({
  entryPoints: ["app.js"],
  bundle: true,
  minify: true,
  write: false,
  legalComments: "inline",
  target: "es2022",
});
const license = ["three", "fflate"]
  .map((n) => read("node_modules/" + n + "/LICENSE", "utf8"))
  .join("\n");
writeFileSync(
  "studio.html",
  read("template.html", "utf8").replace(
    "/*APP*/",
    () => result.outputFiles[0].text,
  ) +
    "\n<!--" +
    license +
    "-->\n",
);
