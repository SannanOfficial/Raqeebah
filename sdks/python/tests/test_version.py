import importlib.metadata

import raqeebah
from raqeebah._version import __version__


def test_the_reported_version_matches_the_installed_distribution() -> None:
    """``__version__`` is a literal because the examples are meant to run straight
    out of a clone, where an ``importlib.metadata`` lookup finds nothing.

    This is what stops it drifting: the version reaches the dashboard in every
    ambient run's metadata, and a stale one there is a lie about which client
    produced the run.
    """
    assert __version__ == importlib.metadata.version("raqeebah-sdk")


def test_the_version_is_exported() -> None:
    assert raqeebah.__version__ == __version__
