"""Send events to Raqeebah from inside your application.

The CLI watches a process from outside and can only report what an exit code told
it. An SDK is called from within the work, so it knows what it was measuring and
can assert ``success`` or ``failure`` outright.

::

    from raqeebah import Buffering, Config, Raqeebah

    raqeebah = Raqeebah.connect(Config(
        server="https://logs.internal:3000",
        service_id=service_id,
        api_key=api_key,
        buffer=Buffering.durable("/var/lib/myapp/raqeebah"),
    ))

    raqeebah.log("starting the nightly report")

    @raqeebah.track("nightly-report")
    def generate_report(): ...

    generate_report()

    # Required. See below.
    raqeebah.shutdown(5.0)

Flush before you exit
---------------------

:meth:`Raqeebah.flush` or :meth:`Raqeebah.shutdown` must be called before the
process ends. An ``atexit`` handler cannot do it — draining is a network wait,
and by the time ``atexit`` runs there is no time left to spend on one. What the
handler does instead is report that events are being abandoned, so the omission
is visible rather than silent.

What the guarantees are
-----------------------

``raqeebah.log(…)`` returns once the event is **committed to the buffer**, which
is the same promise the CLI makes: an outage or a crash delays delivery rather
than losing it. It does *not* mean the server has it — delivery happens on a
background thread, and its troubles are reported to a :class:`Reporter` rather
than raised from the call that produced the event. A logging call is the wrong
place to discover that a monitoring server is down.

That guarantee depends on :meth:`Buffering.durable`. With
:meth:`Buffering.in_memory` there is no disk, and unsent events die with the
process.
"""

from __future__ import annotations

from ._client import Raqeebah
from ._config import Buffering, Config, DefaultReporter
from ._errors import (
    BufferFailure,
    ConfigError,
    FlushTimeout,
    RaqeebahError,
    ServerError,
    TransportError,
)
from ._run import Run
from ._sender import Reporter, Trouble
from ._version import __version__

__all__ = [
    "BufferFailure",
    "Buffering",
    "Config",
    "ConfigError",
    "DefaultReporter",
    "FlushTimeout",
    "Raqeebah",
    "RaqeebahError",
    "Reporter",
    "Run",
    "ServerError",
    "TransportError",
    "Trouble",
    "__version__",
]
