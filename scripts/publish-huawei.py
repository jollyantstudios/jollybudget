#!/usr/bin/env python3
"""Uploads an APK to Huawei AppGallery.

    scripts/publish-huawei.py Jolly-Budget-0.17.1-android-no-google-universal.apk

By default this only replaces the package in the app's draft version: open AppGallery Connect,
check it and submit it there. --submit sends it for review, to be released once approved.
README.md ("Publishing to the stores") explains the API client. Its ID and key are read from
HUAWEI_CLIENT_ID and HUAWEI_CLIENT_SECRET. Needs only Python.
"""

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

PACKAGE = "com.jollyant.jollybudget"
# Huawei is still checking the uploaded package.
STILL_PROCESSING = 204144660


def request(method, url, *, headers=None, body=None, kind="application/json"):
    call = urllib.request.Request(
        url, data=body, headers={"Content-Type": kind, **(headers or {})}, method=method
    )
    try:
        with urllib.request.urlopen(call, timeout=900) as response:
            return json.loads(response.read())
    except urllib.error.HTTPError as error:
        sys.exit(f"AppGallery refused ({error.code}): {error.read().decode(errors='replace')}")
    except urllib.error.URLError as error:
        sys.exit(f"Could not reach AppGallery: {error.reason}")


def result_of(answer):
    """The code and message, which come inside a successful HTTP response."""
    ret = answer.get("ret") or {}
    if isinstance(ret, str):
        ret = json.loads(ret)
    return ret.get("code", 0), ret.get("msg", "")


def checked(answer, step):
    code, text = result_of(answer)
    if code != 0:
        sys.exit(f"{step} failed ({code}): {text}")
    return answer


def upload(url, auth, apk):
    boundary = uuid.uuid4().hex
    fields = {"authCode": auth, "fileCount": "1", "parseType": "1"}
    body = b"".join(
        f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
        for name, value in fields.items()
    )
    body += (
        f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{apk.name}"\r\n'
        "Content-Type: application/octet-stream\r\n\r\n"
    ).encode()
    body += apk.read_bytes() + f"\r\n--{boundary}--\r\n".encode()
    answer = request(
        "POST",
        url,
        body=body,
        headers={"Accept": "application/json"},
        kind=f"multipart/form-data; boundary={boundary}",
    )
    try:
        stored = answer["result"]["UploadFileRsp"]["fileInfoList"][0]
        # The API spells it "Ulr".
        return stored.get("fileDestUlr") or stored["fileDestUrl"]
    except (KeyError, IndexError, TypeError):
        sys.exit(f"Uploading the package failed: {json.dumps(answer)}")


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("apk", type=Path, help="the no-google universal .apk")
    parser.add_argument("--submit", action="store_true", help="send it for review as well")
    parser.add_argument("--notes", default="", help="what's new, up to 500 characters")
    parser.add_argument("--notes-language", default="en-US")
    parser.add_argument("--wait", type=int, default=60, help=argparse.SUPPRESS)
    parser.add_argument(
        "--api", default="https://connect-api.cloud.huawei.com/api", help=argparse.SUPPRESS
    )
    options = parser.parse_args()
    if options.apk.suffix != ".apk" or not options.apk.is_file():
        sys.exit(f"{options.apk} is not an .apk file.")
    if "-no-google-" not in options.apk.name:
        sys.exit("Use the no-google APK: most Huawei phones have no Google services.")
    if len(options.notes) > 500:
        sys.exit(f"The notes have {len(options.notes)} characters; AppGallery takes 500.")
    client, secret = (os.environ.get(f"HUAWEI_CLIENT_{part}") for part in ("ID", "SECRET"))
    if not client or not secret:
        sys.exit("Set HUAWEI_CLIENT_ID and HUAWEI_CLIENT_SECRET.")

    answer = request(
        "POST",
        f"{options.api}/oauth2/v1/token",
        body=json.dumps(
            {"grant_type": "client_credentials", "client_id": client, "client_secret": secret}
        ).encode(),
    )
    token = checked(answer, "Signing in").get("access_token")
    if not token:
        sys.exit("Signing in failed: check HUAWEI_CLIENT_ID and HUAWEI_CLIENT_SECRET.")
    headers = {"Authorization": f"Bearer {token}", "client_id": client}

    def call(method, path, body=None, **query):
        url = f"{options.api}/publish/v2/{path}?{urllib.parse.urlencode(query)}"
        data = None if body is None else json.dumps(body).encode()
        return request(method, url, headers=headers, body=data)

    found = checked(call("GET", "appid-list", packageName=PACKAGE), "Finding the app")
    if not found.get("appids"):
        sys.exit(f"AppGallery Connect has no app with the package name {PACKAGE} yet.")
    app = found["appids"][0]["value"]

    print(f"Uploading {options.apk.name}…", flush=True)
    place = checked(
        call("GET", "upload-url", appId=app, suffix="apk", releaseType=1), "Getting an upload URL"
    )
    stored = upload(place["uploadUrl"], place["authCode"], options.apk)
    package = {
        "fileName": options.apk.name,
        "fileDestUrl": stored,
        "size": options.apk.stat().st_size,
    }
    checked(
        call(
            "PUT", "app-file-info", {"fileType": 5, "files": [package]}, appId=app, releaseType=1
        ),
        "Adding the package to the draft",
    )
    if options.notes:
        notes = {"lang": options.notes_language, "newFeatures": options.notes}
        checked(call("PUT", "app-language-info", notes, appId=app), "Updating what's new")
    if not options.submit:
        print("The package is in the draft version. Check and submit it in AppGallery Connect.")
        return

    for attempt in range(10):
        answer = call("POST", "app-submit", {}, appId=app, releaseType=1)
        code, _ = result_of(answer)
        if code != STILL_PROCESSING or attempt == 9:
            break
        print("Huawei is still processing the package…", flush=True)
        time.sleep(options.wait)
    checked(answer, "Submitting for review")
    print("Sent for review. AppGallery releases it when it is approved.")


if __name__ == "__main__":
    main()
