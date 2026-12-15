import { readFileSync } from "node:fs";
import typescript from "@rollup/plugin-typescript";
import { nodeResolve } from "@rollup/plugin-node-resolve";
import replace from "@rollup/plugin-replace";
import externalGlobals from "rollup-plugin-external-globals";

const manifest = JSON.parse(readFileSync("plugin.json", "utf8"));

// Decky supplies React and its UI at runtime. Only bundle the ES modules we use.
export default {
  input: "./src/index.tsx",
  context: "window",
  external: ["react", "react-dom", "@decky/ui"],
  treeshake: { preset: "smallest" },
  plugins: [
    typescript(),
    nodeResolve({ browser: true }),
    externalGlobals({
      react: "SP_REACT",
      "react/jsx-runtime": "SP_JSX",
      "react-dom": "SP_REACTDOM",
      "@decky/ui": "DFL",
      "@decky/manifest": JSON.stringify(manifest),
    }),
    replace({ preventAssignment: true, "process.env.NODE_ENV": JSON.stringify("production") }),
  ],
  output: { dir: "dist", format: "esm", exports: "default" },
};
