// The two Next.js front ends both use `eslint-config-next`, which is unusable
// for a package with no React and no bundler. This is the plain
// typescript-eslint recommendation instead.
import js from "@eslint/js";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist/**", "node_modules/**"] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    rules: {
      // The buffer hands back rows as `unknown`-shaped records and the hooks
      // receive whatever pino or winston chose to emit. Both are cast at a
      // single narrow boundary with a comment; a blanket ban would only move
      // the cast somewhere less visible.
      "@typescript-eslint/no-explicit-any": "off",
      // `tsc --noEmit` already catches an undefined identifier, and with more
      // precision. Left on, this rule's only contribution is not knowing about
      // Node's globals in the one plain-JavaScript file here.
      "no-undef": "off",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
    },
  },
);
