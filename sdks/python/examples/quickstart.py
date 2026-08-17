"""The smallest complete program: connect, record a few lines, shut down.

::

    export RAQEEBAH_SERVER=https://logs.internal:3000
    export RAQEEBAH_SERVICE_ID=…
    export RAQEEBAH_API_KEY=rqb_…

    python examples/quickstart.py

This sends real events to a real server. After it runs, the dashboard shows one
run — the *ambient* run, opened by ``connect`` and left open — with an ``init``
event and the three lines below.
"""

from common import config
from raqeebah import Raqeebah

# `connect` is not just construction. It checks the key's shape locally, then
# makes a real `POST /services/whoami` call, so a wrong key fails here — in front
# of you — instead of surfacing later as a signature rejection on a background
# thread the application never sees.
raqeebah = Raqeebah.connect(config())

print(f"connected; the ambient run is {raqeebah.run_id}")

# Returns once the event is committed to the buffer, *not* once the server has
# it. Delivery happens on a background thread and its troubles go to a Reporter —
# see the `delivery_health` example. A logging call is the wrong place to
# discover that a monitoring server is down.
raqeebah.log("quickstart started")

raqeebah.log_with("reticulating splines", {"splines": 42, "phase": "warmup"})

raqeebah.log("quickstart finished")

# Not optional. An `atexit` handler cannot drain — draining is a network wait, and
# by then there is no time left to spend on one — so without this the last events
# wait for the next start instead of going out now. The timeout is what stops a
# process hanging on its way out because the monitoring server is down.
raqeebah.shutdown(5.0)

print("everything recorded has reached the server")
