# TimeDesk auto update

Installed TimeDesk (normal and Host) on Windows updates itself from the `timedesk-releases` R2 bucket, served at
`https://timedesk-updates.timelapsesoftware.com`. Timelapse Admin decides which release each PC runs.

## How it works

1. **Release build.** A `timedesk-*` tag (or a manual nightly) builds both installers. The step "Publish TimeDesk update
   to R2" uploads them to `<release>/` in the bucket with `manifest.json` (each installer's URL, size and SHA-256) and
   `manifest.json.sig` (Ed25519, signed with the TimeDesk release key). `releases.json` lists the published releases.
   The release label is the tag without `timedesk-` (e.g. `1.0.0`) or the nightly label, and is built into the app
   as `TIMEDESK_RELEASE`.
2. **Check-in.** Every 5 minutes TimeDesk checks in with timedesk-api (`src/timedesk_checkin.rs`). It sends its release,
   whether it is a Host, whether it can update itself, and the result of its last update.
3. **Rollout.** In Timelapse Admin staff pick the release for every PC, and optionally a newer one for chosen test PCs.
   A PC on another release is told the release and its manifest URL.
4. **On the PC** (`src/updater/timedesk.rs`): it checks the manifest's signature against the release key built into
   the app, picks the installer for its flavor, waits until nobody is connected, downloads it and checks the SHA-256,
   then installs it silently with `--update`, as RustDesk's own updater did.
5. **Safety net.**
   - The TimeDesk service is set to restart itself 10 s, 30 s and 60 s after it stops unexpectedly.
   - Before installing, the program folder is copied to `%ProgramData%\TimeDesk\update\previous` and a SYSTEM
     scheduled task, "TimeDesk update check", is registered for 6 minutes later (and 6 minutes after a reboot).
   - A release writes `healthy.txt` once it has run for a minute. If the task doesn't find the new release there, it
     stops TimeDesk, puts the old folder back and starts the service again. The old release reports "rolled back".
   - A release that failed or was rolled back on a PC isn't tried again there; roll out a fixed release instead.
     Download or signature errors are retried after an hour.

Builds without the release key (local builds, or before the setup below) never update themselves. If timedesk-api is
down, PCs keep running what they have.

## One-time setup

1. **Release key.** On a trusted PC with Python and `pip install pynacl`, run
   `python3 res/timedesk-update/publish_update.py keygen`. In the TimeDesk repo's Settings > Secrets and variables > Actions:
   - Variables: `TIMEDESK_UPDATE_PUBLIC_KEY` = the public key.
   - Secrets: `TIMEDESK_UPDATE_SIGNING_KEY` = the secret. Also keep a copy in a password manager. Losing it means
     installed PCs can't be updated until they are reinstalled with a new key; leaking it lets someone sign updates.
2. **R2 upload key.** In Cloudflare, R2 > Manage API tokens > Create API token, permission "Object Read & Write",
   bucket `timedesk-releases` only. Add as secrets: `TIMEDESK_R2_ACCOUNT_ID` (the Cloudflare account ID),
   `TIMEDESK_R2_ACCESS_KEY_ID` and `TIMEDESK_R2_SECRET_ACCESS_KEY`.
3. **timedesk-api.** Deploy the version in krisan012/timedesk-server `timedesk-api/` (see its README).

The first build made after step 1 is the first that can update itself. PCs on older installs need one manual install
of it.

## Releasing

1. Tag `timedesk-MAJOR.MINOR.PATCH` (semver, e.g. `timedesk-1.0.1`) on master. The build publishes
   the update. Never reuse a version: the build would overwrite that release.
2. In Timelapse Admin > TimeDesk > Updates, set the test release and test PCs first. Watch their version and update
   result on the TimeDesk page.
3. When they look good, set the release for everyone.
