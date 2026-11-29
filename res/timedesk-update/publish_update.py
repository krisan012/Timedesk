#!/usr/bin/env python3
"""Publish a TimeDesk release to the timedesk-releases R2 bucket, for auto update (src/updater/timedesk.rs).

  publish_update.py keygen
      Makes a new release key. Prints the public key (repo variable TIMEDESK_UPDATE_PUBLIC_KEY) and the private seed
      (repo secret TIMEDESK_UPDATE_SIGNING_KEY). Run once, on a trusted PC.

  publish_update.py manifest --release R --base-url URL --client FILE --host FILE [--arch x86_64] --out DIR
      Writes DIR/manifest.json and DIR/manifest.json.sig (signed with TIMEDESK_UPDATE_SIGNING_KEY from the environment)
      and copies the installers into DIR under their published names.

  publish_update.py upload --release R --dir DIR [--channel release|nightly]
      Uploads DIR to <bucket>/<release>/ (installers first, the manifest last) and adds the release to releases.json,
      which Timelapse Admin lists. Needs TIMEDESK_R2_ACCOUNT_ID, TIMEDESK_R2_ACCESS_KEY_ID and
      TIMEDESK_R2_SECRET_ACCESS_KEY.

Needs pynacl (and boto3 for upload).
"""

import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import shutil
import sys

# Must match MANIFEST_SIGNATURE_CONTEXT in src/updater/timedesk.rs.
SIGNATURE_CONTEXT = b"TimeDesk release manifest v1\n"
RELEASE_RE = re.compile(r"^[A-Za-z0-9._+-]{1,64}$")
BUCKET = os.environ.get("TIMEDESK_R2_BUCKET", "timedesk-releases")
INDEX_LIMIT = 100


def signing_key():
    from nacl.signing import SigningKey

    seed = os.environ.get("TIMEDESK_UPDATE_SIGNING_KEY", "").strip()
    if not seed:
        sys.exit("TIMEDESK_UPDATE_SIGNING_KEY is not set")
    key = SigningKey(base64.b64decode(seed))
    expected = os.environ.get("TIMEDESK_UPDATE_PUBLIC_KEY", "").strip()
    public = base64.b64encode(bytes(key.verify_key)).decode()
    if expected and expected != public:
        sys.exit("TIMEDESK_UPDATE_SIGNING_KEY doesn't match TIMEDESK_UPDATE_PUBLIC_KEY; PCs would refuse this release")
    return key


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def build_manifest(release, base_url, files, arch):
    """files: {flavor: (published_name, path)}"""
    base_url = base_url.rstrip("/")
    return {
        "schema": 1,
        "release": release,
        "published_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "files": [
            {
                "flavor": flavor,
                "platform": "windows",
                "arch": arch,
                "url": f"{base_url}/{release}/{name}",
                "size": os.path.getsize(path),
                "sha256": sha256(path),
            }
            for flavor, (name, path) in files.items()
        ],
    }


def sign(manifest_bytes, key):
    return base64.b64encode(key.sign(SIGNATURE_CONTEXT + manifest_bytes).signature).decode()


def cmd_keygen(_):
    from nacl.signing import SigningKey

    key = SigningKey.generate()
    print("Repo variable TIMEDESK_UPDATE_PUBLIC_KEY:", base64.b64encode(bytes(key.verify_key)).decode())
    print("Repo secret   TIMEDESK_UPDATE_SIGNING_KEY:", base64.b64encode(bytes(key)).decode())
    print("Keep the secret only in GitHub secrets and a password manager. Anyone with it can sign TimeDesk updates.")


def cmd_manifest(a):
    if not RELEASE_RE.match(a.release):
        sys.exit(f"bad release label {a.release!r}")
    key = signing_key()
    os.makedirs(a.out, exist_ok=True)
    files = {
        "client": (f"timedesk-{a.release}-{a.arch}.exe", a.client),
        "host": (f"timedesk-host-{a.release}-{a.arch}.exe", a.host),
    }
    for name, path in files.values():
        shutil.copyfile(path, os.path.join(a.out, name))
    manifest = json.dumps(build_manifest(a.release, a.base_url, files, a.arch), indent=2).encode()
    with open(os.path.join(a.out, "manifest.json"), "wb") as f:
        f.write(manifest)
    with open(os.path.join(a.out, "manifest.json.sig"), "w") as f:
        f.write(sign(manifest, key))
    print(manifest.decode())


def r2():
    import boto3

    account = os.environ["TIMEDESK_R2_ACCOUNT_ID"].strip()
    return boto3.client(
        "s3",
        endpoint_url=f"https://{account}.r2.cloudflarestorage.com",
        aws_access_key_id=os.environ["TIMEDESK_R2_ACCESS_KEY_ID"].strip(),
        aws_secret_access_key=os.environ["TIMEDESK_R2_SECRET_ACCESS_KEY"].strip(),
        region_name="auto",
    )


def add_to_index(index, release, channel, published_at):
    index = [r for r in index if r.get("release") != release]
    index.insert(0, {"release": release, "channel": channel, "published_at": published_at})
    return index[:INDEX_LIMIT]


def cmd_upload(a):
    if not RELEASE_RE.match(a.release):
        sys.exit(f"bad release label {a.release!r}")
    s3 = r2()
    names = sorted(os.listdir(a.dir))
    # Installers first, then the signature, then the manifest, so a PC never sees a manifest whose files are missing.
    order = [n for n in names if n.endswith(".exe")] + ["manifest.json.sig", "manifest.json"]
    for name in order:
        content_type = {"manifest.json": "application/json"}.get(name, "application/octet-stream")
        cache = "no-cache" if name.startswith("manifest") else "public, max-age=31536000, immutable"
        s3.upload_file(
            os.path.join(a.dir, name), BUCKET, f"{a.release}/{name}",
            ExtraArgs={"ContentType": content_type, "CacheControl": cache},
        )
        print(f"uploaded {a.release}/{name}")
    with open(os.path.join(a.dir, "manifest.json")) as f:
        published_at = json.load(f)["published_at"]
    try:
        index = json.loads(s3.get_object(Bucket=BUCKET, Key="releases.json")["Body"].read())
    except s3.exceptions.NoSuchKey:
        index = []
    index = add_to_index(index, a.release, a.channel, published_at)
    s3.put_object(
        Bucket=BUCKET, Key="releases.json", Body=json.dumps(index, indent=2).encode(),
        ContentType="application/json", CacheControl="no-cache",
    )
    print(f"releases.json now lists {len(index)} releases")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    sub.add_parser("keygen").set_defaults(func=cmd_keygen)
    m = sub.add_parser("manifest")
    m.add_argument("--release", required=True)
    m.add_argument("--base-url", required=True)
    m.add_argument("--client", required=True)
    m.add_argument("--host", required=True)
    m.add_argument("--arch", default="x86_64")
    m.add_argument("--out", required=True)
    m.set_defaults(func=cmd_manifest)
    u = sub.add_parser("upload")
    u.add_argument("--release", required=True)
    u.add_argument("--dir", required=True)
    u.add_argument("--channel", default="release", choices=["release", "nightly"])
    u.set_defaults(func=cmd_upload)
    a = p.parse_args(argv)
    a.func(a)


if __name__ == "__main__":
    main()
