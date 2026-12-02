"""python3 -m unittest discover res/timedesk-update (needs pynacl)."""

import base64
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import publish_update as p  # noqa: E402

from nacl.signing import SigningKey, VerifyKey  # noqa: E402

SEED = base64.b64encode(bytes(range(32))).decode()


class PublishUpdateTest(unittest.TestCase):
    def test_signs_the_same_bytes_the_pc_checks(self):
        # src/updater/timedesk.rs verifies_a_manifest_signed_by_the_release_script uses this vector.
        key = SigningKey(bytes(range(32)))
        self.assertEqual(base64.b64encode(bytes(key.verify_key)).decode(), "A6EHv/POEL4dcN0Y50vAmWfk1jCbpQ1fHdyGZBJVMbg=")
        sig = base64.b64decode(p.sign(b"{}", key))
        VerifyKey(bytes(key.verify_key)).verify(b"TimeDesk release manifest v1\n{}", sig)

    def test_manifest_lists_both_installers_with_their_checksums(self):
        with tempfile.TemporaryDirectory() as d:
            client, host = os.path.join(d, "a.exe"), os.path.join(d, "b.exe")
            open(client, "wb").write(b"client")
            open(host, "wb").write(b"host!")
            out = os.path.join(d, "out")
            os.environ["TIMEDESK_UPDATE_SIGNING_KEY"] = SEED
            os.environ.pop("TIMEDESK_UPDATE_PUBLIC_KEY", None)
            p.main(["manifest", "--release", "2026.12.01", "--base-url", "https://u.example/", "--client", client,
                    "--host", host, "--out", out])
            raw = open(os.path.join(out, "manifest.json"), "rb").read()
            sig = base64.b64decode(open(os.path.join(out, "manifest.json.sig")).read())
            SigningKey(bytes(range(32))).verify_key.verify(p.SIGNATURE_CONTEXT + raw, sig)
            m = json.loads(raw)
            self.assertEqual(m["release"], "2026.12.01")
            by_flavor = {f["flavor"]: f for f in m["files"]}
            self.assertEqual(by_flavor["host"]["url"], "https://u.example/2026.12.01/timedesk-host-2026.12.01-x86_64.exe")
            self.assertEqual(by_flavor["client"]["size"], 6)
            self.assertEqual(by_flavor["client"]["sha256"], p.sha256(client))
            self.assertTrue(os.path.isfile(os.path.join(out, "timedesk-2026.12.01-x86_64.exe")))

    def test_refuses_a_key_that_doesnt_match_the_built_in_public_key(self):
        os.environ["TIMEDESK_UPDATE_SIGNING_KEY"] = SEED
        os.environ["TIMEDESK_UPDATE_PUBLIC_KEY"] = base64.b64encode(bytes(SigningKey.generate().verify_key)).decode()
        try:
            with self.assertRaises(SystemExit):
                p.signing_key()
        finally:
            os.environ.pop("TIMEDESK_UPDATE_PUBLIC_KEY")

    def test_index_keeps_the_newest_first_without_duplicates(self):
        index = p.add_to_index([{"release": "a"}, {"release": "b"}], "b", "release", "t")
        self.assertEqual([r["release"] for r in index], ["b", "a"])


if __name__ == "__main__":
    unittest.main()
