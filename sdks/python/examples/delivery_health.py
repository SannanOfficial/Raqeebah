"""Where delivery problems go, and where events wait meanwhile.

::

    python examples/delivery_health.py

Nothing in this file is about whether a ``log`` call succeeded — those return as
soon as the event is committed to the buffer, and they almost always succeed.
This is about the other half: a background thread trying to hand those events to
a server that may be slow, throttling, or gone.

To see the interesting callbacks, stop the server while this is running.
"""

from common import config
from raqeebah import Buffering, FlushTimeout, Raqeebah, ServerError, Trouble


class Printer:
    """A ``Reporter`` that says everything out loud.

    The default is ``DefaultReporter``, which routes through the standard
    library's ``logging`` on the ``raqeebah`` logger. An application with its own
    operational channel — a metric, an alert, a dead-man's switch — supplies one
    of these instead.

    ``Reporter`` is a Protocol, so there is no base class to inherit: any object
    with these six methods will do.

    Every method is called from the sender thread while the application runs, so
    none of them should block. Printing and bumping a counter are both fine.
    """

    def __init__(self) -> None:
        self.problems = 0

    def _note(self, message: str) -> None:
        self.problems += 1
        print(f"[raqeebah] {message}")

    def buffer_failed(self, message: str) -> None:
        """The buffer itself failed — a full disk, a permissions change. The
        sender stops after this."""
        self._note(f"the buffer failed: {message}")

    def discarded(self, error: ServerError) -> None:
        """One event the server will never accept, dropped so the queue can move.
        The alternative is a single malformed event wedging everything behind
        it."""
        self._note(f"dropped one event the server refused: {error}")

    def evicted(self, count: int) -> None:
        """Events dropped to keep the buffer inside its age and size bounds — not
        a failure, but it costs events, so it is never silent."""
        self._note(f"{count} event(s) evicted to keep the buffer bounded")

    def failing(self, trouble: Trouble, message: str) -> None:
        """Delivery has started failing. Called once per episode, not per
        attempt, so this is safe to page on."""
        what = (
            # "Too fast", not "wrong". Events stay buffered and go out as the
            # bucket refills, so a throttled sender is still lossless.
            "the server is throttling this service"
            if trouble is Trouble.THROTTLED
            else "the server cannot be reached"
        )
        self._note(f"{what}: {message}")

    def recovered(self) -> None:
        """The other end of ``failing``, after a quiet period."""
        self._note("buffered events are being delivered again")

    def fatal(self, error: ServerError) -> None:
        """The credential was refused. No amount of retrying fixes a wrong or
        revoked key, so the sender stops and the buffered events are kept."""
        self._note(f"this service's credentials were rejected: {error}")

    def flush_timeout(self, timeout: float) -> None:
        """The *sender thread* did not finish inside ``shutdown``'s timeout.

        Not the same event as the ``FlushTimeout`` raised when the buffer itself
        has not drained in time. That one goes to the caller and never arrives
        here; this one has nobody left to return to, because the process is on
        its way out.
        """
        self._note(f"a {timeout}s flush timed out; unsent events stay buffered")


reporter = Printer()

# Where unsent events wait. Durable is the default and the reason the whole design
# exists: an outage or a crash delays delivery rather than losing it. The SDK
# writes `{service_id}.db` inside this directory, in the same format the Rust and
# Node SDKs write.
buffering = Buffering.durable(".raqeebah-example")

# `Buffering.in_memory()` is the other choice, for a process that genuinely may
# not write beside itself — a read-only container, a function runtime. It costs
# the guarantee outright: unsent events die with the process, not delayed but
# gone. It is not a way to avoid deciding where the file goes.

settings = config(buffering)
settings.reporter = reporter
raqeebah = Raqeebah.connect(settings)

for n in range(1, 201):
    raqeebah.log(f"event {n} of 200")

# A deliberately impatient flush. It is bounded on purpose: a process must not
# hang on its way out because the monitoring server is down, so what has not
# drained stays buffered and goes out on the next start.
try:
    raqeebah.flush(0.05)
    print("everything drained within 50ms")
except FlushTimeout as e:
    print(f"50ms was not enough; {e.pending} event(s) are still buffered and will keep")

# `flush` is repeatable — the sender keeps running after it. `shutdown` flushes
# and then stops the sender, and calling it twice is harmless.
#
# It raises the same FlushTimeout when the drain does not finish, which is exactly
# what happens when the server is down — the case this example is about. Worth
# catching rather than letting it end the process: the events are safe on disk,
# and "we could not deliver these yet" is not a crash.
try:
    raqeebah.shutdown(10.0)
    print("everything recorded has reached the server")
except FlushTimeout as e:
    print(
        f"gave up after 10s with {e.pending} event(s) still buffered; "
        "they are on disk and the next start delivers them"
    )

print(f"{reporter.problems} delivery problem(s) reported")
