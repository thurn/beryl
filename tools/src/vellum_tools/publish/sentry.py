"""Asks Sentry whether a commit has crashed anywhere, so promotion can skip it.

The release that the game reports to Sentry is its commit, so every issue whose release tag is the
commit is a report from that version. Any issue counts, resolved or not: giving `query` replaces
the endpoint's default `is:unresolved` filter.
"""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Callable

from .. import secrets

API: str = "https://sentry.io/api/0"
TIMEOUT_SECONDS: float = 30.0

# `urlopen`'s shape, so a test can stand in for the network.
Opener = Callable[[urllib.request.Request, float], Any]


def _open(request: urllib.request.Request, timeout: float) -> Any:
    return urllib.request.urlopen(request, timeout=timeout)


def issues_url(org: str, project: str, commit: str) -> str:
    """The organization issues endpoint (the project endpoint is deprecated), filtered to the
    project and to issues whose release is `commit`. One issue is enough to decide."""
    query = urllib.parse.urlencode(
        {
            "project": project,
            "query": f"release:{commit}",
            "statsPeriod": "14d",
            "limit": "1",
        }
    )
    return f"{API}/organizations/{urllib.parse.quote(org, safe='')}/issues/?{query}"


def crash_reported(
    commit: str, have: secrets.Secrets, opener: Opener = _open
) -> tuple[bool | None, str]:
    """Whether Sentry holds any issue for `commit`: True, False, or None when it could not be
    asked, with a reason to print. Raises `secrets.NotConfigured` when a Sentry key is absent.
    The reason never holds the token."""
    have.require("sentry_org", "sentry_project", "sentry_token")
    request = urllib.request.Request(
        issues_url(have.get("sentry_org"), have.get("sentry_project"), commit),
        headers={"Authorization": f"Bearer {have.get('sentry_token')}"},
    )
    try:
        with opener(request, TIMEOUT_SECONDS) as response:
            body = json.loads(response.read())
    except urllib.error.HTTPError as e:
        return None, f"Sentry answered HTTP {e.code}"
    except (urllib.error.URLError, OSError) as e:
        return None, f"Sentry could not be reached ({type(e).__name__})"
    except ValueError:
        return None, "Sentry's answer is not JSON"
    if not isinstance(body, list):
        return None, "Sentry's answer is not a list of issues"
    if body:
        return True, f"Sentry has {len(body)} or more issues for release {commit[:12]}"
    return False, f"Sentry has no issue for release {commit[:12]}"
