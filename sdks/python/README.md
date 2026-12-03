# raqeebah-sdk

Send events to [Raqeebah](https://raqeebah.syedsannan.com) from inside your
application, rather than watching it from outside.

The CLI wraps a process and can only report what an exit code told it. An SDK is
called from within the work, so it knows what it was measuring and can assert
`success` or `failure` outright. This is the Python SDK; the Rust one lives in
[`crates/sdk`](../../crates/sdk) and the Node one in [`sdks/node`](../node), and
all three behave the same way.

## Add it

Not on PyPI yet. Install it from the repository:

```bash
pip install "raqeebah-sdk @ git+https://github.com/SannanOfficial/Raqeebah@v0.1.0#subdirectory=sdks/python"
```

or from a clone, `pip install ./sdks/python`.

Python 3.10 or later. **No runtime dependencies** — `sqlite3`, `hmac`,
`hashlib`, `uuid`, `http.client` and `logging` are the whole of it, so nothing
this package needs can conflict with anything yours does.

TLS is the interpreter's `ssl` module. Where that is OpenSSL 3.5 or later
(`python -c "import ssl; print(ssl.OPENSSL_VERSION)"`), connections use the
hybrid post-quantum `X25519MLKEM768` key exchange when the server offers it.

## Use it

```python
from raqeebah import Buffering, Config, Raqeebah

raqeebah = Raqeebah.connect(
    Config(
        server="https://logs.internal:3000",
        service_id=service_id,  # from the dashboard
        api_key=api_key,  # the rqb_… key shown once
        buffer=Buffering.durable("/var/lib/myapp/raqeebah"),
    )
)

# A run you drive yourself.
run = raqeebah.run("nightly-report")
run.log("gathering yesterday's rows")
run.success()


# Or the same thing around some work, in either spelling.
@raqeebah.track("nightly-report")
def generate_report(): ...


with raqeebah.track("nightly-report") as run:
    run.log("gathering yesterday's rows")

raqeebah.shutdown(5.0)
```

`connect` is a real handshake, not just construction — it calls
`POST /services/whoami`, so a wrong key fails in front of you rather than
surfacing later as a rejected signature on a background thread. It also opens an
*ambient* run that stays open for the life of the process; bare `raqeebah.log(…)`
calls and the logging handler attach to that one.

`track` returns your work's own value untouched and re-raises what it raised —
Raqeebah watches the work rather than taking part in it, so a recording problem
never becomes your failure. Those problems go to a `Reporter` instead, which you
can supply to route them wherever your other operational messages go.

Timeouts are seconds, as a float, because that is what `time.sleep`,
`Event.wait` and `Thread.join` take.

### What the guarantees are

`raqeebah.log(…)` returns once the event is **committed to the buffer**, not once
the server has it. An outage or a crash delays delivery rather than losing it.
Delivery happens on a background thread and its troubles are reported to the
`Reporter`, because a logging call is the wrong place to discover that a
monitoring server is down.

That guarantee depends on durable buffering. With `Buffering.in_memory()` there
is no disk, and unsent events die with the process — not delayed, gone.

**The shutdown is not optional.** An `atexit` handler cannot drain: draining is a
network wait, and by the time `atexit` runs there is no time left to spend on
one. What the SDK does instead is say so on the way out, through the `Reporter`,
so the omission is visible rather than silent.

`shutdown(timeout)` is bounded by roughly twice `timeout` in the worst case: it
waits that long for the buffer to drain, then that long again for the sender to
stop. Both bounds exist so a process never hangs on its way out because the
monitoring server is down.

## The logging hook

Attach once at startup and every record through that logger is captured too, with
nothing else to change. It attaches to the ambient run.

```python
import logging
from raqeebah.logging import RaqeebahHandler

logging.getLogger().addHandler(RaqeebahHandler(raqeebah))
```

The message becomes the event's message; `level`, `logger`, `module`, `line`,
`function` and anything you passed as `extra=` become its metadata. An exception
logged with `exc_info=True` has its traceback appended to the message, so an
ordinary message search finds the failure it describes.

It composes beside your existing handlers rather than replacing them, and being
a `Handler` means filtering stays `logging`'s own job — this one never disagrees
with what the rest of the process thinks the level is.

**It drops records from the `raqeebah` logger, and that is load-bearing.** The
default `Reporter` writes delivery trouble through the same `logging` facade. So
a server that is down produces a warning, the handler would turn that warning
into an event, and the event would be queued for the server that is down — each
failed attempt producing another. Rust and Node carry that as a warning in their
docs, because their reporter and their hook use different channels. Here they use
the same one, so the loop is closed in code.

## Try it

`examples/` holds four runnable programs. They send real events, so they need a
running server and a service registered in the dashboard:

```bash
export RAQEEBAH_SERVER=https://logs.internal:3000
export RAQEEBAH_SERVICE_ID=[id from the dashboard]
export RAQEEBAH_API_KEY=[key shown once at registration]

python examples/quickstart.py        # connect, log, shut down
python examples/tracked_job.py       # runs, track in both spellings, failures
python examples/delivery_health.py   # buffering and a custom Reporter
python examples/logging_hook.py
```

Four rather than five, unlike the other two SDKs: they each have two hook demos
because they have two logging facades, and Python has one.

Start with `quickstart`; it is about thirty lines. `delivery_health` is the one
to read if you want to know what happens when the server is down — stop the
server while it runs and watch the reporter.

## Checks

```bash
python -m venv .venv && . .venv/bin/activate
pip install -e ".[dev]"

ruff check . && ruff format --check .
pytest
```

The test that matters most is the frozen signing vector in
`tests/test_signing.py`. It is the same vector as `crates/core/src/signing.rs`,
`sdks/node/test/signing.test.ts` and the website's API page, and it is what
proves this client and the Rust client are the same client. If it drifts, every
request one of them makes is rejected as `bad_signature`.

## Where this differs from the Rust SDK

Everything above is the same in all three. These are the places Python forced a
choice, and what was chosen:

- **The API is synchronous.** `crates/core` is deliberately blocking and
  thread-based, and this is that design in Python rather than a simplification of
  it. Rust's SDK is async because Rust applications that want this are; the
  guarantees do not depend on it. Under `asyncio`, `log()` blocks the loop for one
  SQLite commit — the same cost as `logging` writing to a file.
- **There is no ingest worker.** Rust runs one so a blocking commit never lands
  on an async executor. There is no executor here, so the producer commits on its
  own thread, exactly as `crates/cli` does. `log()` returning once the event is
  committed is then a plain fact rather than a promise to keep.
- **`track` takes no function argument.** It is a context manager and a
  decorator, which are Python's two spellings of the same thing. Decorating an
  `async def` raises at decoration time, because calling one returns a coroutine
  immediately and the run would be recorded as a success before the work started.
- **There is no `panicked` flag.** Rust separates a returned `Err` from a panic
  and tags the second. Python has one failure channel, and inventing a
  distinction would put a flag on events that had not earned it.
- **There is no `Disconnected` error.** Rust has one for a worker thread that
  died; there is no worker here to die.

The on-disk buffer is the same format and the same `{service_id}.db` name as the
Rust and Node SDKs', so a service that switches between them still delivers
whatever the previous one had waiting.
