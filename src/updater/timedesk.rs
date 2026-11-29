// TimeDesk auto update.
//
// The 5-minute check-in (src/timedesk_checkin.rs) tells timedesk-api which release this PC runs and whether it is a
// TimeDesk Host. When Timelapse Admin has rolled out another release for this PC, the answer carries
// `"update": {"release": "...", "manifest_url": "https://..."}`. The manifest lists the installers in the
// timedesk-releases R2 bucket with their size and SHA-256 and is signed with the TimeDesk release key, whose public half
// is built into this program (TIMEDESK_UPDATE_PUBLIC_KEY at build time). A PC installs only a file that matches a
// manifest signed with that key, and only while nobody is connected.
//
// Safety net for headless shop servers, Windows only:
// - the TimeDesk service is set to restart itself when it stops unexpectedly;
// - before installing, the current program folder is copied aside and a one-off SYSTEM scheduled task is registered.
//   About 6 minutes later (or 6 minutes after a reboot) the task checks that the new release has been running for a
//   minute. If not, it puts the old folder back and restarts the service. The old release then reports "rolled back".

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use hbb_common::{
    bail,
    config::Config,
    sodiumoxide::crypto::sign::{verify_detached, PublicKey, Signature},
    ResultType,
};
use serde_derive::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Release label set by the release build, e.g. `2026.12.01` for tag `timedesk-2026.12.01`, or the nightly label.
pub const RELEASE: Option<&str> = option_env!("TIMEDESK_RELEASE");
/// Base64 Ed25519 public key of the TimeDesk release key. Builds without it never update themselves.
const UPDATE_PUBLIC_KEY: Option<&str> = option_env!("TIMEDESK_UPDATE_PUBLIC_KEY");
const MANIFEST_SIGNATURE_CONTEXT: &[u8] = b"TimeDesk release manifest v1\n";
const MANIFEST_SCHEMA: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

/// Last update attempt and its result, kept for the check-in.
const REPORT_OPTION: &str = "timedesk-update-report";
/// An update that has been started and not yet confirmed.
const PENDING_OPTION: &str = "timedesk-update-pending";

/// The release this program reports and compares against. Builds without a release label report the app version.
pub fn current_release() -> String {
    match RELEASE {
        Some(r) if !r.trim().is_empty() => r.trim().to_owned(),
        _ => crate::VERSION.to_owned(),
    }
}

/// `host` for TimeDesk Host installs, `client` for the normal app.
pub fn current_flavor() -> &'static str {
    if crate::common::is_timedesk_host() {
        "host"
    } else {
        "client"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Report {
    /// The release the update was going to.
    pub release: String,
    /// `error` (couldn't get or check the installer; tried again later), `installing`, `updated`, `failed` (the
    /// installer ran but the release didn't change) or `rolled_back`. A release that `failed` or was `rolled_back`
    /// isn't tried again on this PC.
    pub status: String,
    #[serde(default)]
    pub error: String,
    /// Unix seconds.
    #[serde(default)]
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Pending {
    from: String,
    to: String,
    at: i64,
}

fn now() -> i64 {
    hbb_common::get_time() / 1000
}

fn load_report() -> Option<Report> {
    serde_json::from_str(&Config::get_option(REPORT_OPTION)).ok()
}

fn save_report(release: &str, status: &str, error: &str) {
    let report = Report {
        release: release.to_owned(),
        status: status.to_owned(),
        error: error.chars().take(300).collect(),
        at: now(),
    };
    if let Ok(s) = serde_json::to_string(&report) {
        Config::set_option(REPORT_OPTION.to_owned(), s);
    }
}

fn load_pending() -> Option<Pending> {
    serde_json::from_str(&Config::get_option(PENDING_OPTION)).ok()
}

/// What the check-in sends about this PC's version and its last update.
pub fn checkin_fields() -> Value {
    json!({
        "release": current_release(),
        "flavor": current_flavor(),
        "auto_update": supported(),
        "update": load_report(),
    })
}

/// Whether this install can update itself: an installed Windows TimeDesk built with the release key.
pub fn supported() -> bool {
    #[cfg(target_os = "windows")]
    {
        update_public_key().is_some() && crate::platform::is_installed() && crate::is_server()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

fn update_public_key() -> Option<PublicKey> {
    let key = crate::decode64(UPDATE_PUBLIC_KEY?.trim()).ok()?;
    PublicKey::from_slice(&key)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub release: String,
    pub manifest_url: String,
}

/// Reads the update part of a check-in answer. None when timedesk-api has nothing for this PC.
pub fn parse_offer(response: &Value) -> Option<Offer> {
    let u = &response["update"];
    let release = u["release"].as_str()?.trim();
    let manifest_url = u["manifest_url"].as_str()?.trim();
    if !is_release_label(release) || !is_https_url(manifest_url) {
        return None;
    }
    Some(Offer {
        release: release.to_owned(),
        manifest_url: manifest_url.to_owned(),
    })
}

/// Whether to act on an offer: a different release than this one, and not one that already failed here. A release
/// that failed or was rolled back on this PC is not tried again; Timelapse rolls out a fixed release instead.
pub fn should_take(offer: &Offer, current: &str, last: Option<&Report>) -> bool {
    if offer.release == current {
        return false;
    }
    match last {
        Some(r) if r.release == offer.release => !matches!(r.status.as_str(), "failed" | "rolled_back"),
        _ => true,
    }
}

/// Release labels are short and plain, e.g. `2026.12.01` or `1.5.3-nightly.20261127.2d0441c`. They end up in the
/// rollback script, so nothing else is accepted.
pub fn is_release_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

fn is_https_url(s: &str) -> bool {
    match url::Url::parse(s) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        }
        Err(_) => false,
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    schema: u32,
    release: String,
    files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ManifestFile {
    pub flavor: String,
    pub platform: String,
    pub arch: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Checks the manifest's signature and picks the installer for this PC. `signature` is the base64 detached Ed25519
/// signature over the context string followed by the manifest bytes exactly as downloaded.
pub fn verify_manifest(
    bytes: &[u8],
    signature: &str,
    key: &PublicKey,
    release: &str,
    flavor: &str,
    platform: &str,
    arch: &str,
) -> ResultType<ManifestFile> {
    let Ok(sig) = crate::decode64(signature.trim()) else {
        bail!("manifest signature is not base64");
    };
    let Ok(sig) = Signature::from_bytes(&sig) else {
        bail!("manifest signature has the wrong length");
    };
    let mut signed = MANIFEST_SIGNATURE_CONTEXT.to_vec();
    signed.extend_from_slice(bytes);
    if !verify_detached(&sig, &signed, key) {
        bail!("manifest signature does not match the TimeDesk release key");
    }
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    if manifest.schema != MANIFEST_SCHEMA {
        bail!("unknown manifest schema {}", manifest.schema);
    }
    if manifest.release != release {
        bail!("manifest is for {}, not {release}", manifest.release);
    }
    let Some(file) = manifest
        .files
        .into_iter()
        .find(|f| f.flavor == flavor && f.platform == platform && f.arch == arch)
    else {
        bail!("release {release} has no {flavor} installer for {platform} {arch}");
    };
    if !is_https_url(&file.url)
        || file.size == 0
        || file.sha256.len() != 64
        || !file.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        bail!("manifest entry for {flavor} is invalid");
    }
    Ok(file)
}

/// Plain file name for the download, taken from the URL's last segment.
pub fn download_file_name(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let name = u.path_segments()?.last()?.to_owned();
    let ok = !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !name.starts_with('.')
        && name.to_ascii_lowercase().ends_with(".exe");
    ok.then_some(name)
}

/// Called once when the check-in loop starts.
pub fn on_start() {
    #[cfg(target_os = "windows")]
    if supported() {
        windows::on_start();
    }
}

/// Called with every check-in answer.
pub fn on_checkin(response: &Value) {
    #[cfg(target_os = "windows")]
    if supported() {
        if let Some(offer) = parse_offer(response) {
            windows::take_offer(offer);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = response;
}

#[cfg(target_os = "windows")]
mod windows {
    use super::*;
    use hbb_common::log;
    use std::{
        path::{Path, PathBuf},
        process::Command,
        sync::{
            atomic::{AtomicBool, Ordering},
            Mutex,
        },
        time::{Duration, Instant},
    };
    use winapi::um::winbase::CREATE_NO_WINDOW;

    /// How long the new release must run before it counts as working.
    const HEALTHY_AFTER: Duration = Duration::from_secs(60);
    /// After this long, a pending update that left the old release running counts as failed. The rollback task runs
    /// after 6 minutes, so a rolled-back release is always older than this.
    const PENDING_TIMEOUT_SECS: i64 = 5 * 60;
    /// A download or signature failure is retried at most this often.
    const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
    const TASK_NAME: &str = "TimeDesk update check";

    static BUSY: AtomicBool = AtomicBool::new(false);
    lazy_static::lazy_static! {
        static ref LAST_FAILURE: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    }

    fn update_dir() -> PathBuf {
        let base = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".to_owned());
        PathBuf::from(base).join("TimeDesk").join("update")
    }

    fn quiet(cmd: &mut Command) -> ResultType<std::process::ExitStatus> {
        use std::os::windows::process::CommandExt;
        Ok(cmd.creation_flags(CREATE_NO_WINDOW).status()?)
    }

    pub(super) fn on_start() {
        set_service_restart();
        let current = current_release();
        // Tell the rollback task that this release runs, once it has stayed up for a minute.
        std::thread::spawn(move || {
            std::thread::sleep(HEALTHY_AFTER);
            let dir = update_dir();
            if let Err(err) = std::fs::create_dir_all(&dir)
                .and_then(|_| std::fs::write(dir.join("healthy.txt"), &current))
            {
                log::warn!("TimeDesk update: can't write the health file: {err}");
            }
            settle_pending(&current);
        });
    }

    /// Restart the service 10 s, 30 s and 60 s after it stops unexpectedly; forget failures after a day.
    fn set_service_restart() {
        let app = crate::get_app_name();
        let res = quiet(Command::new("sc.exe").args([
            "failure",
            app.as_str(),
            "reset=",
            "86400",
            "actions=",
            "restart/10000/restart/30000/restart/60000",
        ]));
        if !matches!(&res, Ok(s) if s.success()) {
            log::warn!("TimeDesk update: can't set the service to restart on failure: {res:?}");
        }
    }

    /// Turns a pending update into a result once its outcome is known.
    fn settle_pending(current: &str) {
        let Some(pending) = load_pending() else {
            return;
        };
        if current == pending.to {
            log::info!("TimeDesk update: now running {current}");
            save_report(&pending.to, "updated", "");
        } else if now() - pending.at >= PENDING_TIMEOUT_SECS {
            let rolled_back = update_dir().join("rolled-back.txt");
            if rolled_back.is_file() {
                log::warn!("TimeDesk update: {} didn't start; back on {current}", pending.to);
                save_report(
                    &pending.to,
                    "rolled_back",
                    "the new version didn't keep running, so the previous version was put back",
                );
            } else {
                save_report(&pending.to, "failed", "the installer didn't finish");
            }
            std::fs::remove_file(rolled_back).ok();
        } else {
            return;
        }
        Config::set_option(PENDING_OPTION.to_owned(), "".to_owned());
    }

    pub(super) fn take_offer(offer: Offer) {
        let current = current_release();
        if !should_take(&offer, &current, load_report().as_ref()) || load_pending().is_some() {
            return;
        }
        if let Some((release, at)) = LAST_FAILURE.lock().unwrap().as_ref() {
            if *release == offer.release && at.elapsed() < RETRY_AFTER {
                return;
            }
        }
        if BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            if let Err(err) = update(&offer, &current) {
                log::warn!("TimeDesk update to {} failed: {err}", offer.release);
                save_report(&offer.release, "error", &err.to_string());
                *LAST_FAILURE.lock().unwrap() = Some((offer.release.clone(), Instant::now()));
            }
            BUSY.store(false, Ordering::SeqCst);
        });
    }

    fn get(url: &str, limit: u64) -> ResultType<Vec<u8>> {
        use std::io::Read;
        let client = crate::hbbs_http::create_http_client_with_url_strict(url)?;
        let response = client.get(url).send()?;
        if !response.status().is_success() {
            bail!("{url}: {}", response.status());
        }
        let mut body = Vec::new();
        response.take(limit + 1).read_to_end(&mut body)?;
        if body.len() as u64 > limit {
            bail!("{url} is too large");
        }
        Ok(body)
    }

    fn update(offer: &Offer, current: &str) -> ResultType<()> {
        let Some(key) = update_public_key() else {
            bail!("this build has no release key");
        };
        let manifest = get(&offer.manifest_url, MAX_MANIFEST_BYTES)?;
        let signature = get(&format!("{}.sig", offer.manifest_url), 1024)?;
        let file = verify_manifest(
            &manifest,
            &String::from_utf8_lossy(&signature),
            &key,
            &offer.release,
            current_flavor(),
            "windows",
            crate::updater::current_update_arch(),
        )?;
        let Some(name) = download_file_name(&file.url) else {
            bail!("unexpected installer name in {}", file.url);
        };
        if !crate::updater::has_no_active_conns() {
            // Try again at the next check-in; nothing is downloaded while someone is connected.
            return Ok(());
        }
        let path = std::env::temp_dir().join(name);
        super::super::download::ensure_verified_update_artifact(&file.url, &path, file.size, &file.sha256)?;
        // Downloading takes a while; check again right before installing.
        if !crate::updater::has_no_active_conns() {
            return Ok(());
        }
        prepare_rollback(current, &offer.release)?;
        Config::set_option(
            PENDING_OPTION.to_owned(),
            serde_json::to_string(&Pending {
                from: current.to_owned(),
                to: offer.release.clone(),
                at: now(),
            })?,
        );
        save_report(&offer.release, "installing", "");
        log::info!("TimeDesk update: installing {} over {current}", offer.release);
        super::super::update_new_version(false, &offer.release, &path, &file.sha256);
        Ok(())
    }

    /// Copies the program folder aside and registers the task that puts it back if the new release doesn't keep
    /// running.
    fn prepare_rollback(current: &str, target: &str) -> ResultType<()> {
        let (_, install_dir, _, _) = crate::platform::get_install_info();
        let install_dir = install_dir.trim_end_matches('\\').to_owned();
        if !Path::new(&install_dir).is_dir() {
            bail!("install folder {install_dir} not found");
        }
        let dir = update_dir();
        std::fs::create_dir_all(&dir)?;
        let previous = dir.join("previous");
        std::fs::remove_file(dir.join("healthy.txt")).ok();
        std::fs::remove_file(dir.join("rolled-back.txt")).ok();
        // robocopy: 0-7 mean success, 8 and above mean some files weren't copied.
        let previous = previous.to_string_lossy().to_string();
        let status = quiet(Command::new("robocopy.exe").args([
            install_dir.as_str(),
            previous.as_str(),
            "/MIR",
            "/R:2",
            "/W:2",
            "/NP",
            "/NFL",
            "/NDL",
        ]))?;
        if status.code().unwrap_or(16) >= 8 {
            bail!("couldn't copy the current version aside (robocopy {status})");
        }
        let script = dir.join("rollback-check.cmd");
        std::fs::write(
            &script,
            rollback_script(
                &crate::get_app_name(),
                &install_dir,
                &dir.to_string_lossy(),
                current,
                target,
            ),
        )?;
        let register = format!(
            "$ErrorActionPreference='Stop';\
             $a=New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '/c \"{script}\"';\
             $t1=New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(6);\
             $t2=New-ScheduledTaskTrigger -AtStartup; $t2.Delay='PT6M';\
             $p=New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest;\
             Register-ScheduledTask -TaskName '{TASK_NAME}' -Action $a -Trigger $t1,$t2 -Principal $p -Force | Out-Null",
            script = script.to_string_lossy().replace('\'', "''"),
        );
        let status = quiet(Command::new("powershell.exe").args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &register,
        ]))?;
        if !status.success() {
            bail!("couldn't register the rollback check ({status})");
        }
        Ok(())
    }

    pub(super) fn rollback_script(
        app: &str,
        install_dir: &str,
        update_dir: &str,
        from: &str,
        to: &str,
    ) -> String {
        // healthy.txt holds the release that has been running for a minute. Anything else means the new release
        // didn't come up, so the copy taken before the update goes back.
        format!(
            "@echo off\r\n\
             chcp 65001 >nul\r\n\
             set \"UPD={update_dir}\"\r\n\
             set /p HEALTHY=<\"%UPD%\\healthy.txt\"\r\n\
             if \"%HEALTHY%\"==\"{to}\" goto done\r\n\
             if not exist \"%UPD%\\previous\\{app}.exe\" goto done\r\n\
             sc stop \"{app}\"\r\n\
             timeout /t 5 /nobreak >nul\r\n\
             taskkill /F /IM \"{app}.exe\"\r\n\
             robocopy \"%UPD%\\previous\" \"{install_dir}\" /MIR /R:5 /W:2 /NP /NFL /NDL\r\n\
             echo {from}>\"%UPD%\\rolled-back.txt\"\r\n\
             sc start \"{app}\"\r\n\
             :done\r\n\
             schtasks /Delete /TN \"{TASK_NAME}\" /F\r\n\
             rmdir /s /q \"%UPD%\\previous\"\r\n"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::sodiumoxide::crypto::sign;

    fn manifest_json(release: &str) -> Vec<u8> {
        json!({
            "schema": 1,
            "release": release,
            "files": [
                {"flavor": "client", "platform": "windows", "arch": "x86_64",
                 "url": "https://updates.example/timedesk/2026.12.01/timedesk-2026.12.01-x86_64.exe",
                 "size": 1234, "sha256": "ab".repeat(32)},
                {"flavor": "host", "platform": "windows", "arch": "x86_64",
                 "url": "https://updates.example/timedesk/2026.12.01/timedesk-host-2026.12.01-x86_64.exe",
                 "size": 1235, "sha256": "cd".repeat(32)}
            ]
        })
        .to_string()
        .into_bytes()
    }

    fn sign_manifest(bytes: &[u8], sk: &sign::SecretKey) -> String {
        let mut signed = MANIFEST_SIGNATURE_CONTEXT.to_vec();
        signed.extend_from_slice(bytes);
        crate::encode64(sign::sign_detached(&signed, sk).to_bytes())
    }

    #[test]
    fn picks_the_installer_for_this_flavor_from_a_signed_manifest() {
        let (pk, sk) = sign::gen_keypair();
        let m = manifest_json("2026.12.01");
        let sig = sign_manifest(&m, &sk);
        let host = verify_manifest(&m, &sig, &pk, "2026.12.01", "host", "windows", "x86_64").unwrap();
        assert!(host.url.ends_with("timedesk-host-2026.12.01-x86_64.exe"));
        assert_eq!(host.size, 1235);
        let client = verify_manifest(&m, &sig, &pk, "2026.12.01", "client", "windows", "x86_64").unwrap();
        assert_eq!(client.sha256, "ab".repeat(32));
        assert!(verify_manifest(&m, &sig, &pk, "2026.12.01", "client", "windows", "aarch64").is_err());
    }

    #[test]
    fn refuses_a_changed_manifest_another_key_or_another_release() {
        let (pk, sk) = sign::gen_keypair();
        let (other_pk, _) = sign::gen_keypair();
        let m = manifest_json("2026.12.01");
        let sig = sign_manifest(&m, &sk);
        let mut changed = m.clone();
        let i = changed.iter().position(|b| *b == b'a').unwrap();
        changed[i] = b'b';
        assert!(verify_manifest(&changed, &sig, &pk, "2026.12.01", "client", "windows", "x86_64").is_err());
        assert!(verify_manifest(&m, &sig, &other_pk, "2026.12.01", "client", "windows", "x86_64").is_err());
        // A genuine manifest for one release can't be passed off as another.
        assert!(verify_manifest(&m, &sig, &pk, "2026.12.02", "client", "windows", "x86_64").is_err());
        // Signing without the context string doesn't verify either.
        let bare = crate::encode64(sign::sign_detached(&m, &sk).to_bytes());
        assert!(verify_manifest(&m, &bare, &pk, "2026.12.01", "client", "windows", "x86_64").is_err());
    }

    #[test]
    fn verifies_a_manifest_signed_by_the_release_script() {
        // Made by res/timedesk-update/publish_update.py's sign() with the seed 0..32 (see test_publish_update.py).
        let pk = PublicKey::from_slice(&crate::decode64("A6EHv/POEL4dcN0Y50vAmWfk1jCbpQ1fHdyGZBJVMbg=").unwrap()).unwrap();
        let m = br#"{"schema":1,"release":"2026.12.01","published_at":"2026-12-01T00:00:00Z","files":[{"flavor":"host","platform":"windows","arch":"x86_64","url":"https://timedesk-updates.timelapsesoftware.com/2026.12.01/timedesk-host-2026.12.01-x86_64.exe","size":42,"sha256":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef"}]}"#;
        let sig = "T64uIxGKTARlt5lLXQYGI+vZoKErAeJXR3K+PLdp3dmt3r0W+dNmlGYQyeISyF7DTZXIYoSBsEABTm7TY363Aw==";
        let file = verify_manifest(m, sig, &pk, "2026.12.01", "host", "windows", "x86_64").unwrap();
        assert_eq!(file.size, 42);
        assert_eq!(download_file_name(&file.url).as_deref(), Some("timedesk-host-2026.12.01-x86_64.exe"));
    }

    #[test]
    fn reads_an_offer_only_with_an_https_manifest() {
        let offer = parse_offer(&json!({"update": {"release": "2026.12.01",
            "manifest_url": "https://updates.example/timedesk/2026.12.01/manifest.json"}}));
        assert_eq!(offer.unwrap().release, "2026.12.01");
        assert_eq!(parse_offer(&json!({"update": null})), None);
        assert_eq!(parse_offer(&json!({})), None);
        assert_eq!(
            parse_offer(&json!({"update": {"release": "x", "manifest_url": "http://plain/manifest.json"}})),
            None
        );
        assert_eq!(
            parse_offer(&json!({"update": {"release": "1\" & del x", "manifest_url": "https://u/m.json"}})),
            None
        );
        assert!(is_release_label("1.5.3-nightly.20261127.2d0441c"));
    }

    #[test]
    fn skips_the_running_release_and_one_that_failed_here() {
        let offer = Offer {
            release: "2026.12.01".into(),
            manifest_url: "https://u/m.json".into(),
        };
        assert!(should_take(&offer, "2026.11.27", None));
        assert!(!should_take(&offer, "2026.12.01", None));
        let report = |status: &str| Report {
            release: "2026.12.01".into(),
            status: status.into(),
            error: String::new(),
            at: 0,
        };
        assert!(!should_take(&offer, "2026.11.27", Some(&report("rolled_back"))));
        assert!(!should_take(&offer, "2026.11.27", Some(&report("failed"))));
        assert!(should_take(&offer, "2026.11.27", Some(&report("installing"))));
        assert!(should_take(&offer, "2026.11.27", Some(&report("error"))));
        // An older release that failed doesn't block a newer one.
        let older = Report {
            release: "2026.11.30".into(),
            ..report("failed")
        };
        assert!(should_take(&offer, "2026.11.27", Some(&older)));
    }

    #[test]
    fn download_names_are_plain_exe_files() {
        assert_eq!(
            download_file_name("https://u/timedesk/2026.12.01/timedesk-2026.12.01-x86_64.exe").as_deref(),
            Some("timedesk-2026.12.01-x86_64.exe")
        );
        assert_eq!(download_file_name("https://u/a/..exe"), None);
        assert_eq!(download_file_name("https://u/a/setup.msi"), None);
        assert_eq!(download_file_name("https://u/a/x%20y.exe"), None);
    }
}
