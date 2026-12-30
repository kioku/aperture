"""Summarize public PR feedback without exposing user-controlled text."""

import json
import re
import subprocess
import sys
from collections import Counter

ASSOCIATIONS = {"OWNER", "MEMBER", "COLLABORATOR", "CONTRIBUTOR", "NONE",
                "FIRST_TIMER", "FIRST_TIME_CONTRIBUTOR", "MANNEQUIN"}
STATES = {"APPROVED", "COMMENTED", "CHANGES_REQUESTED", "DISMISSED", "PENDING"}


def summarize(pages):
    counts = Counter()
    for page in pages:
        for item in page:
            association = item.get("author_association")
            state = item.get("state")
            counts[(association if association in ASSOCIATIONS else "OTHER",
                    state if state in STATES else "OTHER")] += 1
    return [{"association": a, "state": s, "count": n}
            for (a, s), n in sorted(counts.items())]


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"[1-9][0-9]*", sys.argv[1]):
        sys.exit("Usage: python3 scripts/review-metadata.py PR_NUMBER")
    pr = sys.argv[1]
    result = {}
    for kind, path in (("reviews", f"pulls/{pr}/reviews"),
                       ("inline", f"pulls/{pr}/comments"),
                       ("discussion", f"issues/{pr}/comments")):
        try:
            response = subprocess.run(
                ["gh", "api", "--hostname", "github.com", "--paginate", "--slurp",
                 f"repos/kioku/aperture/{path}?per_page=100"],
                capture_output=True, check=True, timeout=60)
            result[kind] = summarize(json.loads(response.stdout))
        except (OSError, ValueError, TypeError, AttributeError, subprocess.SubprocessError):
            sys.exit("Unable to verify feedback metadata")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
