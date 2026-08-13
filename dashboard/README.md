# Raqeebah dashboard

The web interface to the Raqeebah server in `../crates/server/`. Sign in, read
the event register, tail a run or a service in terminal view, compare several
side by side, manage services and users, and verify the hash chains.

## Running it

It needs the Rust server up first. Copy `.env.example` to `.env` and set
`RQ_API_URL` if the server is not on `http://127.0.0.1:3000`.

```bash
npm install
npm run dev      # port 3001 — the Rust server takes 3000
```

The browser never contacts the Rust server directly. Every read is made
server-to-server by a Server Component forwarding the session cookie, which is
why there is no CORS layer and why the Rust server can bind to loopback.

## Checks

```bash
npm run check    # eslint, tsc, and the design invariants
npm run build    # catches what dev does not
```

`CLAUDE.md` in this directory covers the architecture, the design system and
the Next.js 16 behaviours this app depends on.
