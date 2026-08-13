# Raqeebah: An Open Source Logs Monitoring Platform
Raqeebah is a self-hosted platform made for the collective monitoring and management of your application logs, scheduled job logs, crash logs, etc. in a structured manner. It provides one centralized dashboard to view and structure live broadcasts of data from all across your services.
### Data Collection Points
1.  **Raqeebah CLI:** Put `raqeebah run` in front of any command and it broadcasts that command's output to Raqeebah:
    ```bash
    raqeebah run [project name] [process name] -- python app.py
    raqeebah run [project name] [process name] -- node index.js
    raqeebah run [project name] [process name] -- ./process.sh
    raqeebah run [project name] [process name] -- process.exe
    ```
    It is a transparent prefix, not a daemon: it stays in the foreground, prints the command's output to your terminal as it arrives, and exits with the command's own exit code. So it can be dropped into a cron entry or a systemd `ExecStart` without changing how that thing behaves, and backgrounding stays yours to decide — as with `time` or `nohup`.

    The `--` is only needed when the command itself begins with a hyphen, but it is worth writing anyway.

    One case that surprises people: `raqeebah run … -- pm2 start app` wraps *pm2*, which returns as soon as it has told its daemon to launch something. You get pm2's startup chatter and nothing else, because the application's own output goes to pm2's log files. That is the `raqeebah watch` case below.
2. **Raqeebah file change tracking:** Follows a text file and reports new lines as they are written:
    ```bash
    raqeebah watch [project name] [process name] file.txt
    ```
    Also foreground, and long-lived by nature — run it under systemd or a supervisor if you want it to survive a logout. It follows the file through rotation and truncation, starts from the end of the file rather than replaying its history (`--from-start` if you want that), and remembers where it had reached, so lines written while it was stopped are still picked up when it starts again.
3. **Raqeebah SDK:** For when you want to send from inside the program rather than watch it from outside. The Rust, Python and Node.js SDKs do two things:
    - **Trackers** around specified functions, recording initiation, execution, and success or failure. Unlike the CLI, an SDK knows what it is measuring, so it can assert `success` or `failure` outright.
    - **Logging hooks** attached once at startup to your existing setup (Python's `logging`, Node's `winston`/`pino`). After that every call through that logger is captured and tagged with its source, with nothing else to change.

### What Raqeebah Currently Does Not Track:
1. Remote file changes
2. Changes over the network
3. Async/Buffered logging may sometimes delay in appearance, but won't be lost.
### How It Works
Raqeebah's data transmission works via regular HTTP POST requests. The data transmission is authenticated via API keys, HMAC signing, and expiry windows, where each service has its own API key. And all three of the transmission methods use the same protocol to transmit textual data over to the central Raqeebah server. The configuration of the server location, etc., can be done via the `raqeebah init` command or by using the SDKs.
On the user end, there's a dashboard for creating projects, adding users, setting permissions, viewing different transmissions in comparison mode, advanced search, similarity search, and more.

Each execution is a **run**, and its events carry a status. `log` is ordinary output. The rest mark the run's shape: `init` when it starts, and one of `success`, `failure` or `finished` when it ends. `finished` is what the CLI reports for any non-zero exit code, because a wrapper cannot know what a non-zero code means for an arbitrary program — `grep` exits 1 when it matched nothing, `diff` exits 1 when files differ, and calling either a failure would be a claim the data does not support. The dashboard shows such a run as "ended, outcome unknown" and puts the exit code in the event's metadata. An SDK, which does know what it is measuring, can assert `success` or `failure` outright.

Nothing is lost to a server outage or a crash. Events are written to a local SQLite buffer before any attempt to send them, deleted only once the server has confirmed them, and whatever is left over is delivered by the next run — resent byte for byte, so the server recognises anything it already has instead of storing it twice.

The server meters ingestion per service: 1000 events a second sustained, with a 20,000-event burst so a sender that was offline can empty its buffer at full speed. Past that it answers `429` with a `Retry-After`, which senders treat as "wait, then try again" rather than an error — so a service that runs hot is slowed rather than dropped, and nothing is lost. Set `INGEST_EVENTS_PER_SECOND` and `INGEST_BURST_EVENTS` to change it, or `INGEST_EVENTS_PER_SECOND=0` to turn it off. Storage here is append-only and undeletable, so an unmetered runaway is the one mistake with no clean-up story.

Shutting down is orderly: on `SIGTERM` the server stops accepting, lets in-flight requests finish, tells open dashboard streams to reconnect later, signs any chain heads still waiting, and closes both stores. A second signal exits at once, and `SHUTDOWN_TIMEOUT_SECONDS` (default 30) bounds the wait either way.
### Getting Started

**1. Run the server.** Take a release binary or build it with `cargo build --release`, give it a `DATABASE_URL`, and apply the schema from `crates/server/migrations/` — the server does not run migrations itself, deliberately: applying them needs privileges the running server should not hold. It binds `0.0.0.0:3000`.

**2. Set up the dashboard** and use it to create your projects and users, and to register a service for each process you want watched. Registering shows the API key once, and beside it the exact `raqeebah init service …` command to run on the machine that process lives on.

**3. Install the CLI** wherever you want to send from:

```bash
curl -fsSL https://raqeebah.syedsannan.com/install.sh | sh
```

The script verifies a SHA-256 checksum before installing anything and never calls `sudo`. If piping a script into a shell is not to your taste — and for this audience it often is not — every release publishes binaries and a `SHA256SUMS` file to check them against, so download, verify and move it onto your `PATH` by hand.

Then point it at your server and paste the key:

```bash
raqeebah init server https://your-raqeebah-server:3000
raqeebah init service [project name] [process name] --service-id [id from the dashboard]
```

The key is read from a prompt rather than an argument, so it stays out of your shell history, and the config file it is written to is created `0600`. The CLI only ever holds a service key, which can do nothing but send events for that one service — it never sees a dashboard password.

**4. Start sending**, using the commands above or the SDKs. The dashboard is realtime: it holds an authenticated event stream open, so new events, runs and services appear as they arrive.

For detailed documentation, visit https://raqeebah.syedsannan.com. Have suggestions? Use the Issues section of the repository, or contact me using the form on the website.

This project is licensed under the MIT license as included in the LICENSE file.
