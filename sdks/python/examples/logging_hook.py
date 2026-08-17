"""Capturing an application's existing ``logging`` output.

::

    python examples/logging_hook.py

Attached once at startup, after which every record through that logger is
recorded as well as printed. There is nothing else to change: no call sites, no
wrappers.
"""

import logging

from common import config
from raqeebah import Raqeebah
from raqeebah.logging import RaqeebahHandler

raqeebah = Raqeebah.connect(config())

logger = logging.getLogger("billing")
logger.setLevel(logging.INFO)

# The application's own output, untouched. The Raqeebah handler composes beside
# it rather than replacing it — which is the shape of Rust's `tracing` layer, and
# unlike Rust's `log` hook, where one logger per process means capturing has to
# come at the cost of printing.
logger.addHandler(logging.StreamHandler())

# **Attach it to your own logger, not to the root, unless you mean it.** Rust's
# tracing layer earned this warning the hard way: an unfiltered hook captures
# every library in the process, and delivering those records emits more of them.
#
# The one loop that would survive here is closed in code rather than in a
# comment: `DefaultReporter` reports delivery trouble through this same `logging`
# facade, so the handler refuses records from the `raqeebah` logger outright.
# Without that, a server being down would produce a warning, the warning would
# become an event, and the event would be queued for the server that is down.
logger.addHandler(RaqeebahHandler(raqeebah))

# The message becomes the event's message; `level`, `logger`, `module`, `line`,
# `function` and anything passed as `extra=` become its metadata.
logger.info("gathered yesterday's rows", extra={"rows": 18_204, "source": "ledger"})
logger.warning("the billing API took %dms", 2_400, extra={"retries": 3})
logger.debug("this one is below the level and never arrives")

try:
    raise ValueError("the shard was locked by another writer")
except ValueError:
    # The traceback is appended to the message rather than tucked into metadata,
    # so an ordinary message search finds the failure it describes.
    logger.exception("rebuilding the index failed")

# Everything lands on the *ambient* run — the one `connect` opened — because a
# handler is installed once for the process and has no run of its own.
print(f"captured against run {raqeebah.run_id}")

# `logging.Handler.flush` is deliberately not a drain: it is expected to return
# promptly and has no way to report a timeout, whereas draining to the server is a
# bounded wait that can fail. This is where that happens, and where the outcome is
# something you can see.
raqeebah.shutdown(5.0)
