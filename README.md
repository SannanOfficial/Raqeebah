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

### Similarity search

Off by default, and **experimental**. When enabled, the server embeds every log line it stores and can then find events by meaning rather than by words — either "show me events like this one" from any event, or a free-text search. Embeddings are computed in this process by a small static model; nothing is sent anywhere, and the server makes no outbound network call to do it.

**It is expensive.** Embedding runs on the same CPU that serves ingest, and every message pays for it. This is not built for very large volumes or for servers with little to spare, and there is no way to make it cheap — if you are ingesting hard, leave it off.

Three things to know before switching it on:

- It needs pgvector, created once by a superuser: `CREATE EXTENSION vector;`. The server will not do this for you, for the same reason it does not run migrations.
- It needs a model directory containing `config.json`, `tokenizer.json` and `model.safetensors` — [potion-base-8M](https://huggingface.co/minishlab/potion-base-8M) is a good default at about 30 MB. Point `EMBEDDING_MODEL_PATH` at it and set `ENABLE_VECTOR=true`. Without a model path the feature stays off whatever `ENABLE_VECTOR` says.
- **Only events recorded after you switch it on are searchable.** There is no backfill. Everything from that moment on is covered.

**Coverage is guaranteed, and the guarantee is structural.** Every event carrying a message is written into an embedding queue *in the same transaction that stores the event*, so a queued item and its event become visible at the same instant. Nothing depends on the order rows were written in, on a clock, or on the worker being alive when the event arrived — a queued event survives a crash, a restart, and an outage of any length, and is embedded when the worker comes back. Coverage is *eventual*, not instant: an event is searchable a moment after it is stored, and the search page tells you when anything is still pending. You can check the guarantee directly:

```sql
SELECT count(*) AS gaps FROM events e
  LEFT JOIN event_embeddings ee ON ee.event_id = e.id AND ee.event_ts = e.timestamp
  LEFT JOIN embedding_queue  q  ON  q.event_id = e.id AND  q.event_ts = e.timestamp
 WHERE e.message IS NOT NULL AND ee.event_id IS NULL AND q.event_id IS NULL
   AND e.created_at >= (SELECT enabled_at FROM embedding_epoch);   -- expect 0
```

An event that repeatedly fails to embed is quarantined rather than retried forever — one bad line must not block everything queued behind it. Quarantined events are counted and reported on the search page, because a hidden exclusion is worse than a stated one.

Two limits worth knowing. **Long messages are embedded from roughly their first 2 KB**: ingest accepts a megabyte, and the model truncates well below that, so a large stack trace is matched on its opening rather than its whole text. And **upgrade by stopping the old server before starting the new one** — a previous binary still serving ingest does not write queue rows, and those events would never be embedded. The query above will tell you if that happened.

Changing models later means the stored vectors are the wrong width, and the server refuses to start rather than let a mismatch fail every insert silently. To change model, drop `event_embeddings` **and** `embedding_epoch` together: dropping the table alone leaves the old enabled-from date in place, so the server would consider the discarded history covered when it no longer is. Dropping both discards existing embeddings, not events, and coverage restarts from that moment.

A redacted event has no embedding, and cannot acquire one afterwards. Tombstoning deletes the queue entry first — which blocks if the worker is mid-flight on that event — and then the stored vector, in the same transaction that destroys the message. That ordering is deliberate: an embedding is a lossy copy of the text, and leaving one behind would let someone confirm a guess about destroyed content, which is exactly what the content salt exists to prevent.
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
