# Contributing to Raqeebah

Contributions are welcome. This file is about how to make one easy to accept —
what a good change looks like, what to run before you open the pull request, and
where things live.

## Keep a pull request to one thing

One or two commits, one context. The subject line should describe the change,
and the body should describe why it was needed.

A pull request carrying a broad list of features is not accepted, however good
each item is. This is not about effort or line count — a single change can be
large. It is that a mixed PR cannot be reviewed as a unit, and cannot be
reverted as one either: when one of the five features turns out to be wrong,
undoing it means picking it back out of a commit that also holds four things
worth keeping. Send them separately and each one can be judged, merged and, if
it comes to it, backed out on its own.

If a change genuinely needs a refactor first, that is two pull requests: the
refactor, which changes no behaviour, and then the change, which is small
because the refactor already landed.

## Using an LLM

Allowed. There is no disclosure ritual and no penalty attached to the tool.

The condition is ownership. Whoever opens the pull request has read every line,
understands why each one is there, and can answer for it in review — including
the parts that look obvious. If a reviewer asks why a lock is held across that
await, or why that error is swallowed, "the model wrote it that way" is not an
answer, and the PR waits until it is.

What that rules out in practice is generated code that was never read: plausible
functions that duplicate something already in `crates/core`, comments that
describe behaviour the code does not have, tests that assert what the
implementation happens to do rather than what it should do, and error handling
invented to make a compiler quiet. Those are the failure modes worth watching
for in your own diff before you send it.

## Run what CI runs

`.github/workflows/ci.yml` is the authority; this is the same list so you do not
have to read the YAML.

```bash
cargo fmt --all --check

# The server's integration tests stand up a schema per test. They skip without a
# database, so run them with one — CI refuses to let them skip.
DATABASE_URL=postgres://postgres:postgres@localhost:5432/raqeebah_test \
  cargo test --workspace

# The collector and the code it shares with the SDK are held to deny-warnings:
# both are dropped onto other people's hosts and into other people's processes.
cargo clippy -p raqeebah --all-targets -- -D warnings
cargo clippy -p raqeebah-core --all-targets -- -D warnings
cargo clippy -p raqeebah-sdk --all-targets --all-features -- -D warnings
cargo clippy -p server --all-targets

# The SDK's hooks are feature-gated, so the default build is checked separately.
# A cfg that only compiles with every feature on is a break for anyone who
# wanted just track().
cargo check -p raqeebah-sdk --all-targets

# The CLI ships as a static musl binary.
rustup target add x86_64-unknown-linux-musl
CC_x86_64_unknown_linux_musl=musl-gcc \
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc \
  cargo build -p raqeebah --target x86_64-unknown-linux-musl
ldd target/x86_64-unknown-linux-musl/debug/raqeebah   # must find no shared libraries

shellcheck website/public/install.sh
```

**The JavaScript is not in CI, so it is on you.** If you touched any of it:

```bash
cd website   && npm run lint && npm run build
cd dashboard && npm run check          # lint, tsc --noEmit, and the design invariants
cd sdks/node && npm run check          # lint, tsc --noEmit, and node --test
```

For `sdks/node`, also `npm run build` if you changed the shape of the package —
it produces the dual ESM/CJS output and then checks that both entry points
actually load, which nothing else catches.

## Where things live

| Path | What it is |
| --- | --- |
| `crates/core` | The half of a sender that has nothing to do with where events come from: the buffer, batching, signing, transport. Blocking, no tokio. Shared by the CLI and the SDK. |
| `crates/cli` | The `raqeebah` binary — `run`, `watch`, `init`. Client-side; it sits beside your code, not on the server. |
| `crates/sdk` | The `raqeebah-sdk` library. Async, built on the same buffer and sender the CLI uses. Runnable demos in `crates/sdk/examples/`. |
| `sdks/node` | `@raqeebah/sdk`, the same SDK for Node.js. No `crates/core` to share, so it carries its own port of the buffer, batching, signing and transport — held to the same wire behaviour by a signing vector both sides test against. Runnable demos in `sdks/node/examples/`. |
| `crates/server` | The `raqeebah-server` binary and the library its integration tests drive in process. Migrations in `crates/server/migrations/`, applied by hand — the server deliberately does not apply its own. |
| `dashboard/` | The operator UI. Next.js. |
| `website/` | The public site and `install.sh`. Next.js. |

**Before changing any UI, load that front end's design skill** —
`website/.claude/skills/raqeebah-design/SKILL.md` or
`dashboard/.claude/skills/raqeebah-dashboard-design/SKILL.md`. They hold the
palette, the theming and contrast rules, the layout and motion budget, and the
invariants that are easy to break by tidying. Both front ends also have a
`CLAUDE.md` worth reading first.

Three things that are load-bearing and easy to break by accident:

- **Migrations that have been applied are never edited.** sqlx checksums drift
  silently. Add a new migration file instead.
- **`website/public/install.sh` is a contract with `.github/workflows/release.yml`.**
  The CLI archive's name, the directory inside it and the binary inside that are
  all reconstructed by the script. Changing any of them breaks installs after
  someone has already piped the script into a shell.
- **`hmac` and `sha2` versions are pinned three ways** across `crates/core`,
  `crates/cli` and `crates/server`. The server verifies signatures the core
  produces; a version that drifts on one side only fails at runtime.

- **The signing scheme now has a second implementation.** `sdks/node` computes
  the same HMAC from the same message, and nothing but a test says so. Both
  sides pin the same frozen vector — `crates/core/src/signing.rs` and
  `sdks/node/test/signing.test.ts` — and `website/src/app/docs/api/page.tsx`
  publishes it. Changing the construction means changing all four together, or
  one client starts failing every request with `bad_signature`.

## Commits

The convention in the log:

```
feat: Login rate limiting, CORS update.
fix: Reject a stale timestamp before the body is read.
style: rustfmt the dated helper in tests/search.rs
```

Sentence case after the prefix. `feat:`, `fix:` and `style:` are the prefixes in
use.

## Security

If you have found something that should not be discussed in public, do not open
an issue. Use the contact form on https://raqeebah.syedsannan.com, or email the
address in the repository profile, and say what you found and how to reproduce
it.

## Licence

Raqeebah is MIT licensed. Contributions are accepted under the same licence.
