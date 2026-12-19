#!/usr/bin/env python3
"""Deploy or delete the podnet WARP relay Worker on Cloudflare.

Usage:
  deploy.py deploy NAME [options]
  deploy.py delete NAME [options]

Options:
  --account-id ID        Cloudflare account ID (default: CLOUDFLARE_ACCOUNT_ID)
  --token-file FILE      Cloudflare API token file (default: CLOUDFLARE_API_TOKEN
                         or CLOUDFLARE_API_TOKEN_FILE)
  --relay-token-out FILE File with the X-Relay-Token (default:
                         ~/.config/podnet/cloudflare-NAME.token)
  --compatibility-date D Worker compatibility date (default: 2026-12-19)

The API token needs the account permissions "Workers Scripts Write" and
"Connectivity Directory Admin". The script prints neither token. A relay
token that is already in --relay-token-out is used again.
"""

import argparse
import json
import os
import re
import secrets
import sys
import urllib.error
import urllib.request
from pathlib import Path

API = "https://api.cloudflare.com/client/v4"
HERE = Path(__file__).resolve().parent
WORKER = HERE / "worker.mjs"
NAME_RE = re.compile(r"^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$")


def die(message):
    print("deploy.py: " + message, file=sys.stderr)
    return 1


def read_secret_file(path):
    with open(path, "r", encoding="utf-8") as f:
        return f.read().strip()


def resolve_account(args):
    account = args.account_id or os.environ.get("CLOUDFLARE_ACCOUNT_ID", "")
    account = account.strip()
    if not account:
        raise ValueError("give --account-id or set CLOUDFLARE_ACCOUNT_ID")
    return account


def resolve_api_token(args):
    if args.token_file:
        value = read_secret_file(args.token_file)
    elif os.environ.get("CLOUDFLARE_API_TOKEN_FILE"):
        value = read_secret_file(os.environ["CLOUDFLARE_API_TOKEN_FILE"])
    else:
        value = os.environ.get("CLOUDFLARE_API_TOKEN", "").strip()
    if not value:
        raise ValueError(
            "give --token-file, CLOUDFLARE_API_TOKEN_FILE or CLOUDFLARE_API_TOKEN"
        )
    return value


def api(token, method, path, body=None, content_type="application/json"):
    data = None
    headers = {"Authorization": "Bearer " + token, "Accept": "application/json"}
    if body is not None:
        if isinstance(body, (bytes, bytearray)):
            data = bytes(body)
        else:
            data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = content_type
    req = urllib.request.Request(API + path, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            raw = resp.read()
            status = resp.status
    except urllib.error.HTTPError as err:
        raw = err.read()
        status = err.code
    text = raw.decode("utf-8", errors="replace")
    try:
        parsed = json.loads(text) if text else {}
    except ValueError:
        parsed = {"raw": text[:2000]}
    return status, parsed


def api_errors(body):
    if not isinstance(body, dict):
        return str(body)
    rows = body.get("errors") or []
    if not rows:
        return json.dumps(body)[:500]
    return "; ".join(
        str(row.get("code")) + " " + str(row.get("message"))
        for row in rows
        if isinstance(row, dict)
    )


def relay_token_path(args):
    if args.relay_token_out:
        return Path(os.path.expanduser(args.relay_token_out))
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(
        os.path.expanduser("~"), ".config"
    )
    return Path(base) / "podnet" / ("cloudflare-" + args.name + ".token")


def load_or_create_relay_token(path):
    if path.exists():
        value = path.read_text(encoding="utf-8").strip()
        if len(value) < 16:
            raise ValueError("relay token file is empty or too short: %s" % path)
        return value, False
    value = secrets.token_hex(24)
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd = os.open(str(path), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write(value + "\n")
    os.chmod(str(path), 0o600)
    return value, True


def upload(token, account, name, relay_token, compat_date):
    script = WORKER.read_bytes()
    metadata = {
        "main_module": "worker.mjs",
        "compatibility_date": compat_date,
        "bindings": [
            {"type": "plain_text", "name": "RELAY_TOKEN", "text": relay_token},
            {"type": "vpc_network", "name": "EGRESS", "network_id": "cf1:network"},
        ],
    }
    boundary = "----podnet" + secrets.token_hex(8)
    body = bytearray()
    body += ("--" + boundary + "\r\n").encode()
    body += b'Content-Disposition: form-data; name="metadata"\r\n'
    body += b"Content-Type: application/json\r\n\r\n"
    body += json.dumps(metadata).encode("utf-8")
    body += b"\r\n"
    body += ("--" + boundary + "\r\n").encode()
    body += (
        b'Content-Disposition: form-data; name="worker.mjs"; filename="worker.mjs"\r\n'
    )
    body += b"Content-Type: application/javascript+module\r\n\r\n"
    body += script
    body += b"\r\n"
    body += ("--" + boundary + "--\r\n").encode()
    status, parsed = api(
        token,
        "PUT",
        "/accounts/%s/workers/scripts/%s" % (account, name),
        body,
        "multipart/form-data; boundary=" + boundary,
    )
    if not (200 <= status < 300) or not parsed.get("success"):
        raise RuntimeError("upload failed: HTTP %s %s" % (status, api_errors(parsed)))
    status, parsed = api(
        token,
        "POST",
        "/accounts/%s/workers/scripts/%s/subdomain" % (account, name),
        {"enabled": True, "previews_enabled": False},
    )
    if not (200 <= status < 300) or not parsed.get("success"):
        raise RuntimeError(
            "enabling workers.dev failed: HTTP %s %s" % (status, api_errors(parsed))
        )
    status, parsed = api(token, "GET", "/accounts/%s/workers/subdomain" % account)
    subdomain = ((parsed.get("result") or {}).get("subdomain") or "").strip()
    if not (200 <= status < 300) or not subdomain:
        raise RuntimeError(
            "reading the workers.dev subdomain failed: HTTP %s %s"
            % (status, api_errors(parsed))
        )
    return "https://%s.%s.workers.dev" % (name, subdomain)


def cmd_deploy(args):
    account = resolve_account(args)
    token = resolve_api_token(args)
    path = relay_token_path(args)
    relay_token, created = load_or_create_relay_token(path)
    if created:
        print("relay token written to %s" % path)
    else:
        print("relay token read from %s" % path)
    url = upload(token, account, args.name, relay_token, args.compatibility_date)
    print("deployed Worker: %s" % url)
    print("")
    print("export PODNET_RELAY=%s" % url)
    print('export PODNET_RELAY_TOKEN="$(cat %s)"' % path)
    return 0


def cmd_delete(args):
    account = resolve_account(args)
    token = resolve_api_token(args)
    status, parsed = api(
        token, "DELETE", "/accounts/%s/workers/scripts/%s" % (account, args.name)
    )
    if not (200 <= status < 300) or not parsed.get("success"):
        return die("delete failed: HTTP %s %s" % (status, api_errors(parsed)))
    print("deleted Worker %s" % args.name)
    return 0


def main():
    parser = argparse.ArgumentParser(
        description="Deploy or delete the podnet WARP relay Worker."
    )
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("deploy", "delete"):
        cmd = sub.add_parser(name)
        cmd.add_argument("name")
        cmd.add_argument("--account-id", default="")
        cmd.add_argument("--token-file", default="")
        if name == "deploy":
            cmd.add_argument("--relay-token-out", default="")
            cmd.add_argument("--compatibility-date", default="2026-12-19")
    args = parser.parse_args()
    if not NAME_RE.match(args.name):
        return die("Worker name must match %s" % NAME_RE.pattern)
    try:
        if args.command == "deploy":
            return cmd_deploy(args)
        return cmd_delete(args)
    except (ValueError, RuntimeError, OSError) as err:
        return die(str(err))


if __name__ == "__main__":
    sys.exit(main())
