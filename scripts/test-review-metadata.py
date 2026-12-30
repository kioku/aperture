"""Exercise the feedback filter without network access."""

import contextlib
import io
import json
import runpy
import subprocess
import sys
from pathlib import Path
from unittest.mock import patch

main = runpy.run_path(str(Path(__file__).with_name("review-metadata.py")))["main"]
secret = "synthetic-untrusted-text"
pages = [[{"body": secret, "author_association": "NONE", "state": "COMMENTED"}],
         [{"author_association": secret, "state": secret}]]
output = io.StringIO()
with patch.object(sys, "argv", ["script", "42"]), patch("subprocess.run") as call:
    call.return_value.stdout = json.dumps(pages).encode()
    with contextlib.redirect_stdout(output):
        main()
    assert call.call_count == 3
    assert secret not in output.getvalue()
    for counts in json.loads(output.getvalue()).values():
        assert sum(row["count"] for row in counts) == 2
    call.side_effect = subprocess.CalledProcessError(1, ["gh"], stderr=secret)
    try:
        main()
    except SystemExit as exc:
        assert str(exc) == "Unable to verify feedback metadata"
    else:
        raise AssertionError("Expected failed request to stop processing")
