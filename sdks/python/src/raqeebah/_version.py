"""Reported in the ambient run's ``init`` metadata, so a reader can tell which
client produced a run.

A literal rather than an ``importlib.metadata`` lookup: that only works once the
package is installed, and the examples are meant to run straight out of a clone.
``tests/test_version.py`` asserts it still matches the installed distribution, so
it cannot drift silently.
"""

__version__ = "0.1.0"
