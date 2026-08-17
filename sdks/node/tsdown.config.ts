import { defineConfig } from "tsdown";

export default defineConfig({
  // Three entries, not one. The subpath exports mirror the Rust crate's
  // optional features: `track` and `run` must be reachable without pulling a
  // hook — and therefore without pulling `winston-transport` — into the graph.
  entry: ["src/index.ts", "src/hooks/pino.ts", "src/hooks/winston.ts"],
  format: ["esm", "cjs"],
  dts: true,
  clean: true,
  target: "node22",
  platform: "node",
  // `node:sqlite` is loaded lazily by src/buffer.ts and must stay a runtime
  // require, not something the bundler tries to resolve at build time.
  external: ["node:sqlite", "winston-transport"],
});
