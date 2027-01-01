#!/usr/bin/env python3
"""Uploads an Android App Bundle to Google Play.

    scripts/publish-google-play.py Jolly-Budget-0.17.1-android.aab --track internal

By default the release is left as a draft: open Play Console, check it and roll it out there.
--release rolls it out on the track at once. README.md ("Publishing to the stores") explains the
service account. Its JSON key is read from PLAY_SERVICE_ACCOUNT_JSON, or from the file named by
GOOGLE_APPLICATION_CREDENTIALS. Needs only Python and openssl.
"""

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

PACKAGE = "com.jollyant.jollybudget"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"


def b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def request(method, url, *, token=None, body=None, kind="application/json", length=None):
    headers = {"Content-Type": kind}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if length is not None:
        headers["Content-Length"] = str(length)
    call = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(call, timeout=900) as response:
            text = response.read()
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")
        try:
            answer = json.loads(detail)["error"]
            detail = answer["message"] if isinstance(answer, dict) else detail
        except (ValueError, KeyError, TypeError):
            pass
        sys.exit(f"Google Play refused ({error.code}): {detail}")
    except urllib.error.URLError as error:
        sys.exit(f"Could not reach Google Play: {error.reason}")
    return json.loads(text) if text else {}


def access_token() -> str:
    raw = os.environ.get("PLAY_SERVICE_ACCOUNT_JSON")
    if not raw:
        path = os.environ.get("GOOGLE_APPLICATION_CREDENTIALS")
        if not path:
            sys.exit("Set PLAY_SERVICE_ACCOUNT_JSON or GOOGLE_APPLICATION_CREDENTIALS.")
        raw = Path(path).read_text()
    account = json.loads(raw)
    now = int(time.time())
    claims = {
        "iss": account["client_email"],
        "scope": SCOPE,
        "aud": account["token_uri"],
        "iat": now,
        "exp": now + 3600,
    }
    unsigned = ".".join(
        b64(json.dumps(part).encode()) for part in ({"alg": "RS256", "typ": "JWT"}, claims)
    )
    # openssl reads the key from a file; this one is readable only by this user and deleted.
    with tempfile.NamedTemporaryFile("w") as key:
        key.write(account["private_key"])
        key.flush()
        signature = subprocess.run(
            ["openssl", "dgst", "-sha256", "-sign", key.name],
            input=unsigned.encode(),
            stdout=subprocess.PIPE,
            check=True,
        ).stdout
    form = {
        "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
        "assertion": f"{unsigned}.{b64(signature)}",
    }
    return request(
        "POST",
        account["token_uri"],
        body=urllib.parse.urlencode(form).encode(),
        kind="application/x-www-form-urlencoded",
    )["access_token"]


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("bundle", type=Path, help="the .aab to upload")
    parser.add_argument(
        "--track",
        default="internal",
        help="internal, alpha (closed testing), beta (open testing), production, or the name of "
        "your own closed track",
    )
    parser.add_argument("--release", action="store_true", help="roll it out instead of a draft")
    parser.add_argument("--notes", default="", help="what's new, up to 500 characters")
    parser.add_argument("--notes-language", default="en-US")
    parser.add_argument(
        "--api", default="https://androidpublisher.googleapis.com", help=argparse.SUPPRESS
    )
    options = parser.parse_args()
    if options.bundle.suffix != ".aab" or not options.bundle.is_file():
        sys.exit(f"{options.bundle} is not an .aab file.")
    if len(options.notes) > 500:
        sys.exit(f"The notes have {len(options.notes)} characters; Google Play takes 500.")

    token = access_token()
    app = f"/androidpublisher/v3/applications/{PACKAGE}/edits"
    # Nothing changes in Play Console until the edit is committed at the end.
    edit = request("POST", options.api + app, token=token, body=b"{}")["id"]
    base = f"{options.api}{app}/{edit}"
    print(f"Uploading {options.bundle.name}…", flush=True)
    with options.bundle.open("rb") as body:
        code = request(
            "POST",
            f"{options.api}/upload{app}/{edit}/bundles?uploadType=media",
            token=token,
            body=body,
            kind="application/octet-stream",
            length=options.bundle.stat().st_size,
        )["versionCode"]

    release = {
        "versionCodes": [str(code)],
        "status": "completed" if options.release else "draft",
    }
    if options.notes:
        release["releaseNotes"] = [{"language": options.notes_language, "text": options.notes}]
    track = f"{base}/tracks/{urllib.parse.quote(options.track, safe='')}"
    releases = [release]
    if not options.release:
        # A draft is added beside what people have now; an earlier draft is replaced.
        current = request("GET", track, token=token).get("releases", [])
        releases += [old for old in current if old.get("status") != "draft"]
    request(
        "PUT",
        track,
        token=token,
        body=json.dumps({"track": options.track, "releases": releases}).encode(),
    )
    request("POST", f"{base}:commit", token=token, body=b"")
    if options.release:
        print(f"Version {code} is rolling out on the {options.track} track, once Google approves it.")
    else:
        print(f"Version {code} is a draft on the {options.track} track. Roll it out in Play Console.")


if __name__ == "__main__":
    main()
