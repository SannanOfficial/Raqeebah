"""Runs: the thing the CLI cannot do.

::

    python examples/tracked_job.py

A wrapper watching from outside only ever learns an exit code, which is why
``raqeebah run`` reports ``finished`` and puts the code in metadata. Called from
inside the work, the SDK knows what it was measuring, so it asserts ``success``
or ``failure`` outright.

Six shapes, in order: a run that succeeds, a run that fails with a reason,
``track`` as a decorator over work that returns, as a decorator over work that
raises, and as a context manager. Then one run deliberately left open.
"""

from common import config
from raqeebah import Raqeebah


class IndexFailed(Exception):
    """An ordinary application exception. Its message is what the failure event
    carries."""


raqeebah = Raqeebah.connect(config())


def explicit_success() -> None:
    """The long form: start a run, say things about it, end it yourself."""
    # The name is carried in the init event's metadata. There is no run-name
    # column — a run is identified by its id — but metadata is searchable, so
    # that is where a readable label belongs.
    run = raqeebah.run("nightly-report")
    print(f"run {run.id} — nightly-report")

    run.log("gathering yesterday's rows")
    run.log_with("rows gathered", {"rows": 18_204})

    run.success()


def explicit_failure() -> None:
    """A failure carries a reason, and the reason is searchable."""
    run = raqeebah.run("upload-invoices")
    print(f"run {run.id} — upload-invoices")

    run.log("connecting to the billing API")

    # The reason goes in the event's `message`, not its metadata, so someone
    # searching for the failure finds it with an ordinary message search.
    run.failure_with(
        "billing API refused the batch", {"status": 502, "batch": "2026-08-14"}
    )


@raqeebah.track("rebuild-index")
def rebuild_index(succeed: bool) -> int:
    """The short form. `track` opens the run, calls the work, and ends the run
    according to what the work did — a fresh run per call."""
    if not succeed:
        raise IndexFailed("the shard was locked by another writer")
    return 9_812


def tracked_success() -> None:
    # The work's own value comes back untouched — same type, same value. Raqeebah
    # is watching the work, not taking part in it.
    print(f"rebuild-index returned {rebuild_index(True)}")


def tracked_failure() -> None:
    try:
        print(f"unexpectedly rebuilt {rebuild_index(False)} rows")
    except IndexFailed as e:
        # `IndexFailed`, not some wrapper Raqeebah invented. A recording problem
        # never becomes the caller's problem, and the exception stays the
        # caller's own; recording trouble goes to the Reporter instead.
        print(f"rebuild-index failed as expected: {e}")


def tracked_block() -> None:
    """The other spelling. Same run, same outcomes — useful when the unit of work
    is a block rather than a function, and it hands you the run so you can log
    against it."""
    try:
        with raqeebah.track("import-ledger") as run:
            run.log("reading the header row")
            rows: list[str] = []
            # An empty file where a header row was expected. Raises, which is the
            # point.
            print(f"ledger header: {rows[0]}")
    except IndexError as e:
        print(f"import-ledger raised; the run is recorded as a failure: {e}")


def left_open() -> None:
    """Not every run has an outcome yet, and that is a real state rather than a
    missing one."""
    run = raqeebah.run("long-migration")
    print(f"run {run.id} — long-migration, left open")
    run.log("started; this one outlives the process")

    # No terminal event. The server's rollup reports it as `open` rather than
    # guessing an outcome — the same reading the ambient run gets, since a process
    # that is still running has neither succeeded nor failed.


explicit_success()
explicit_failure()
tracked_success()
tracked_failure()
tracked_block()
left_open()

raqeebah.shutdown(5.0)
