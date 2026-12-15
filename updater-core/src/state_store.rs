//! Inactive-slot journal prototype. No installer, child execution, or app files
//! are touched. The host must provision an isolated, access-controlled root.

use std::{
    fmt::Write as _,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use ring::rand::{SecureRandom, SystemRandom};
use semver::Version;
use serde::{Deserialize, Serialize};

use super::{Channel, Error as PlanError, InstallState, MAX_MANIFEST, Phase, VerifiedPayload};

const STATE: &str = "rollback-state.json";
const LOCK: &str = "rollback-state.lock";

/// Only these fixed names can describe an application slot.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    A,
    B,
}

impl Slot {
    fn dirname(self) -> &'static str {
        match self {
            Self::A => "slot-a",
            Self::B => "slot-b",
        }
    }

    fn other(self) -> Slot {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u8,
    active_slot: Slot,
    state: InstallState,
}

#[derive(Debug)]
pub enum Error {
    Locked,
    Missing,
    Existing,
    Changed,
    InvalidRecord,
    UnsafePath,
    SyncUncertain,
    Plan(PlanError),
    Io(io::Error),
}

impl From<PlanError> for Error {
    fn from(value: PlanError) -> Self {
        Self::Plan(value)
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// A durable record's intended trial target. This type never spawns a process.
pub struct LaunchPlan {
    pub slot: Slot,
    pub version: Version,
}

/// Keeps an OS file lock for its lifetime. Dropping the guard releases it; the
/// lock file itself must never be removed or replaced.
pub struct StateStore {
    root: PathBuf,
    _lock: WriterLock,
    record: Record,
    bytes: Vec<u8>,
    healthy: bool,
}

impl StateStore {
    /// Open an existing store. A missing, foreign-channel, unsafe or malformed
    /// record is an error, never an opportunity to reset anti-replay state.
    pub fn open(root: &Path, channel: Channel) -> Result<Self, Error> {
        let (root, lock) = open_lock(root)?;
        let bytes = read_record(&root.join(STATE))?;
        let record: Record = serde_json::from_slice(&bytes).map_err(|_| Error::InvalidRecord)?;
        if record.schema != 1 || record.state.check(channel).is_err() {
            return Err(Error::InvalidRecord);
        }
        Ok(Self { root, _lock: lock, record, bytes, healthy: true })
    }

    /// Bootstrap a trusted first install into an existing private directory.
    ///
    /// Publishes with a same-directory hard link (fail if destination exists),
    /// not replacement; a previous record is never clobbered. Do not call this
    /// as recovery for a missing or invalid existing installation.
    pub fn initialize(root: &Path, channel: Channel, version: Version, sequence: u64) -> Result<Self, Error> {
        let (root, lock) = open_lock(root)?;
        let dest = root.join(STATE);
        match fs::symlink_metadata(&dest) {
            Ok(_) => return Err(Error::Existing),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let record = Record { schema: 1, active_slot: Slot::A, state: InstallState::new(channel, version, sequence)? };
        let bytes = serde_json::to_vec(&record).map_err(|_| Error::InvalidRecord)?;
        let sibling = write_sibling(&root, &bytes)?;
        match fs::hard_link(&sibling.0, &dest) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(Error::Existing),
            Err(e) => return Err(e.into()),
        };
        drop(sibling);
        sync_directory(&root)?;
        Ok(Self { root, _lock: lock, record, bytes, healthy: true })
    }

    /// The current known-good slot and its version, provided the store is healthy.
    pub fn active(&self) -> Result<(Slot, &Version), Error> {
        self.require_healthy()?;
        Ok((self.record.active_slot, self.record.state.active()))
    }

    /// Resolve only a known slot name under the private root; reject a symlink,
    /// reparse point or nondirectory if the slot already exists.
    pub fn slot_path(&self, slot: Slot) -> Result<PathBuf, Error> {
        self.require_healthy()?;
        let path = self.root.join(slot.dirname());
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_dir() || unsafe_link(&meta) => Err(Error::UnsafePath),
            Ok(_) => Ok(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(path),
            Err(e) => Err(e.into()),
        }
    }

    /// Return the allowed inactive slot before the host stages verified bytes.
    /// An unfinished trial must be resolved first.
    pub fn inactive(&self) -> Result<Slot, Error> {
        self.require_healthy()?;
        if self.record.state.trial.is_some() {
            return Err(Error::Plan(PlanError::Busy));
        }
        Ok(self.record.active_slot.other())
    }

    /// Save one verified inactive trial after the host prepared that slot.
    /// `now` is trusted UTC epoch seconds sampled after payload verification.
    /// A time rejection does not change the journal. This does not assert
    /// that the host extracted or synced app files.
    pub fn stage(&mut self, payload: VerifiedPayload, now: u64) -> Result<Slot, Error> {
        let slot = self.inactive()?;
        self.slot_path(slot)?;
        let state = self.record.state.stage(payload, now)?;
        self.replace(state, self.record.active_slot)?;
        Ok(slot)
    }

    /// Durably mark a one-shot trial started *before* the caller launches.
    pub fn start_trial(&mut self) -> Result<LaunchPlan, Error> {
        self.require_healthy()?;
        let slot = self.record.active_slot.other();
        self.slot_path(slot)?;
        let (state, version) = self.record.state.start_trial()?;
        self.replace(state, self.record.active_slot)?;
        Ok(LaunchPlan { slot, version })
    }

    /// Select the trial slot only after the caller's process-specific health proof.
    pub fn confirm(&mut self, version: &Version) -> Result<(), Error> {
        self.require_healthy()?;
        let slot = self.record.active_slot.other();
        self.slot_path(slot)?;
        let state = self.record.state.confirm(version)?;
        self.replace(state, slot)
    }

    /// Recover a previously started but unconfirmed trial after restart, keeping
    /// the active slot and newly persisted anti-replay counters.
    pub fn recover_interrupted(&mut self) -> Result<bool, Error> {
        self.require_healthy()?;
        let interrupted = self.record.state.trial.as_ref().is_some_and(|t| t.phase == Phase::Started);
        if interrupted {
            self.rollback()?;
        }
        Ok(interrupted)
    }

    /// Abandon a pending trial, leaving both slots untouched.
    pub fn rollback(&mut self) -> Result<(), Error> {
        self.require_healthy()?;
        if self.record.state.trial.is_none() {
            return Ok(());
        }
        self.replace(self.record.state.rollback(), self.record.active_slot)
    }

    fn require_healthy(&self) -> Result<(), Error> {
        if self.healthy { Ok(()) } else { Err(Error::SyncUncertain) }
    }

    fn replace(&mut self, state: InstallState, active_slot: Slot) -> Result<(), Error> {
        self.require_healthy()?;
        let record = Record { schema: 1, active_slot, state };
        let bytes = serde_json::to_vec(&record).map_err(|_| Error::InvalidRecord)?;
        let dest = self.root.join(STATE);
        match read_record(&dest) {
            Ok(current) if current == self.bytes => {}
            Ok(_) => { self.healthy = false; return Err(Error::Changed); }
            Err(e) => { self.healthy = false; return Err(e); }
        }
        let sibling = write_sibling(&self.root, &bytes)?;
        // Both names are same-directory. Never delete the working record to
        // retry a replacement, including when Windows sharing blocks rename.
        fs::rename(&sibling.0, &dest)?;
        drop(sibling);
        // Once publication succeeds, neither an error nor an unconfirmed sync
        // can safely be reported as "old record still authoritative."
        self.record = record;
        self.bytes = bytes;
        if sync_directory(&self.root).is_err() {
            self.healthy = false;
            return Err(Error::SyncUncertain);
        }
        Ok(())
    }
}

fn unsafe_link(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(unix)]
    {
        false
    }
}

fn private_file_options() -> OpenOptions {
    let mut opts = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    opts
}

struct WriterLock(File);

impl Drop for WriterLock {
    fn drop(&mut self) {
        // Release explicitly, even if a concurrent Unix fork briefly holds
        // an inherited descriptor before exec closes its copy.
        let _ = self.0.unlock();
    }
}

fn open_lock(root: &Path) -> Result<(PathBuf, WriterLock), Error> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || unsafe_link(&meta) {
        return Err(Error::UnsafePath);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::UnsafePath);
        }
    }
    let root = root.canonicalize()?;
    let path = root.join(LOCK);
    match fs::symlink_metadata(&path) {
        Ok(meta) if unsafe_link(&meta) || !meta.is_file() => return Err(Error::UnsafePath),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let lock = private_file_options().read(true).write(true).create(true).truncate(false).open(path)?;
    match lock.try_lock() {
        Ok(()) => Ok((root, WriterLock(lock))),
        Err(std::fs::TryLockError::WouldBlock) => Err(Error::Locked),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

fn read_record(path: &Path) -> Result<Vec<u8>, Error> {
    let meta = fs::symlink_metadata(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound { Error::Missing } else { e.into() }
    })?;
    if unsafe_link(&meta) || !meta.is_file() {
        return Err(Error::UnsafePath);
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(MAX_MANIFEST as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST {
        return Err(Error::InvalidRecord);
    }
    Ok(bytes)
}

struct Sibling(PathBuf);

impl Drop for Sibling {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_sibling(root: &Path, bytes: &[u8]) -> Result<Sibling, Error> {
    let mut nonce = [0u8; 16];
    SystemRandom::new().fill(&mut nonce).map_err(|_| io::Error::other("state temporary name unavailable"))?;
    let mut name = String::from(".state-");
    for b in nonce {
        write!(name, "{b:02x}").expect("format to String");
    }
    let path = root.join(name);
    let mut file = private_file_options().write(true).create_new(true).open(&path)?;
    let sibling = Sibling(path);
    // Close the handle before deletion on failure, including on Windows.
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    result?;
    Ok(sibling)
}

#[cfg(unix)]
fn sync_directory(root: &Path) -> Result<(), Error> {
    File::open(root)?.sync_all().map_err(|_| Error::SyncUncertain)
}

#[cfg(windows)]
fn sync_directory(_root: &Path) -> Result<(), Error> {
    // Rust's portable File API does not provide a Windows directory flush.
    // Sibling bytes were synced before replacement; abrupt power loss is not
    // covered by this prototype, even if namespace replacement succeeds.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, ExitStatus};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            Self::with_prefix("anilib-state-test")
        }

        fn with_prefix(prefix: &str) -> Self {
            let mut nonce = [0; 16];
            SystemRandom::new().fill(&mut nonce).unwrap();
            let name = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
            let path = std::env::temp_dir().join(format!("{prefix}-{name}"));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            builder.create(&path).unwrap();
            Self(path)
        }

        fn initialize(&self) -> StateStore {
            StateStore::initialize(&self.0, Channel::Stable, version("1.0.0"), 4).unwrap()
        }

        fn open(&self) -> StateStore {
            StateStore::open(&self.0, Channel::Stable).unwrap()
        }

        fn child(&self, task: &str) -> ExitStatus {
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "state_store::tests::journal_child"])
                .env("ANILIB_JOURNAL_TEST_TASK", task)
                .env("ANILIB_JOURNAL_TEST_ROOT", &self.0)
                .output()
                .unwrap()
                .status
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn version(text: &str) -> Version { Version::parse(text).unwrap() }

    fn payload(target: &str, sequence: u64) -> VerifiedPayload {
        // Test the persistence layer in isolation; signature and byte checks
        // have independent tests in the core and publisher.
        VerifiedPayload {
            release: super::super::VerifiedRelease {
                channel: Channel::Stable, version: version(target), sequence,
                issued_at: 10, expires_at: 20,
                trusted_key: [0; 32], asset_name: Channel::Stable.windows_asset_name(),
                url: String::new(), length: 0, sha256: [0; 32],
            }
        }
    }

    #[test]
    fn journal_child() {
        let Some(task) = std::env::var_os("ANILIB_JOURNAL_TEST_TASK") else { return };
        let root = PathBuf::from(std::env::var_os("ANILIB_JOURNAL_TEST_ROOT").unwrap());
        if task == "locked" {
            assert!(matches!(StateStore::open(&root, Channel::Stable), Err(Error::Locked)));
        } else if task == "interrupted" || task == "interrupted-after-rotation" {
            let mut writer = StateStore::open(&root, Channel::Stable).unwrap();
            let launch = writer.start_trial().unwrap();
            let (slot, release) = if task == "interrupted" {
                (Slot::B, "1.1.0")
            } else {
                (Slot::A, "1.2.0")
            };
            assert_eq!((launch.slot, launch.version), (slot, version(release)));
            // Skip destructors; the OS must release the lock on process exit.
            std::process::exit(73);
        } else {
            panic!("unknown child test task")
        }
    }

    #[test]
    fn exclusive_os_lock_and_process_exit_recover_the_old_slot() {
        let f = Fixture::new();
        let mut initial = f.initialize();
        assert!(f.child("locked").success());
        assert_eq!(initial.inactive().unwrap(), Slot::B);
        let good = initial.slot_path(Slot::A).unwrap();
        let candidate = initial.slot_path(Slot::B).unwrap();
        fs::create_dir(&good).unwrap();
        fs::create_dir(&candidate).unwrap();
        fs::write(good.join("marker"), b"known-good bytes").unwrap();
        fs::write(candidate.join("marker"), b"candidate bytes").unwrap();
        initial.stage(payload("1.1.0", 5), 15).unwrap();
        assert!(!initial.recover_interrupted().unwrap());
        drop(initial);
        assert_eq!(f.child("interrupted").code(), Some(73));
        let mut recovered = f.open();
        assert!(recovered.recover_interrupted().unwrap());
        assert_eq!(recovered.active().unwrap(), (Slot::A, &version("1.0.0")));
        assert_eq!(fs::read(good.join("marker")).unwrap(), b"known-good bytes");
        assert_eq!(fs::read(candidate.join("marker")).unwrap(), b"candidate bytes");
        assert!(matches!(recovered.stage(payload("1.1.0", 5), 15), Err(Error::Plan(PlanError::Replay))));
        assert!(matches!(recovered.stage(payload("1.0.1", 6), 15), Err(Error::Plan(PlanError::NotAnUpgrade))));
        drop(recovered);
        assert!(!f.open().recover_interrupted().unwrap());
    }

    #[test]
    fn stale_candidate_leaves_durable_record_and_both_slots_intact() {
        let f = Fixture::new();
        let mut store = f.initialize();
        let record = f.0.join(STATE);
        let before = fs::read(&record).unwrap();
        let active = store.slot_path(Slot::A).unwrap();
        let inactive = store.slot_path(Slot::B).unwrap();
        for (slot, bytes) in [(&active, b"good"), (&inactive, b"next")] {
            fs::create_dir(slot).unwrap();
            fs::write(slot.join("marker"), bytes).unwrap();
        }
        for now in [9, 20, 21] {
            assert!(matches!(
                store.stage(payload("1.1.0", 5), now),
                Err(Error::Plan(PlanError::InvalidTime))
            ));
            assert_eq!(fs::read(&record).unwrap(), before);
        }
        drop(store);
        let mut reopened = f.open();
        assert_eq!(reopened.active().unwrap(), (Slot::A, &version("1.0.0")));
        assert_eq!(fs::read(active.join("marker")).unwrap(), b"good");
        assert_eq!(fs::read(inactive.join("marker")).unwrap(), b"next");
        // The expired attempt did not burn the version or sequence.
        assert_eq!(reopened.stage(payload("1.1.0", 5), 19).unwrap(), Slot::B);
    }

    #[test]
    fn failed_launch_cancels_the_started_record_without_resetting_replay_state() {
        use crate::trial_supervisor::{Error as TrialError, PreparedTrial};
        use std::time::{Duration, Instant};

        let f = Fixture::new();
        let mut store = f.initialize();
        let good = store.slot_path(Slot::A).unwrap();
        let candidate = store.slot_path(Slot::B).unwrap();
        for (slot, bytes) in [(&good, b"good"), (&candidate, b"next")] {
            fs::create_dir(slot).unwrap();
            fs::write(slot.join("marker"), bytes).unwrap();
        }
        store.stage(payload("1.1.0", 5), 15).unwrap();
        let trial = PreparedTrial::begin(&mut store, Instant::now(), Duration::from_secs(5)).unwrap();
        assert_eq!(trial.plan().slot, Slot::B);
        let missing = candidate.join("no-candidate-binary.exe");
        let failure = match trial.record_spawn_result(Command::new(missing).spawn()) {
            Err(error) => error,
            Ok((trial, mut child)) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = trial.cancel();
                panic!("disposable missing slot unexpectedly launched");
            }
        };
        assert!(matches!(failure, TrialError::Spawn(e) if e.kind() == io::ErrorKind::NotFound));
        drop(store);

        let mut reopened = f.open();
        assert_eq!(reopened.active().unwrap(), (Slot::A, &version("1.0.0")));
        assert!(!reopened.recover_interrupted().unwrap());
        assert!(matches!(reopened.stage(payload("1.1.0", 5), 15), Err(Error::Plan(PlanError::Replay))));
        assert_eq!(fs::read(good.join("marker")).unwrap(), b"good");
        assert_eq!(fs::read(candidate.join("marker")).unwrap(), b"next");
    }

    #[test]
    fn supervised_trial_waiting_child() {
        if std::env::var_os("ANILIB_TEST_WAIT_ON_STDIN").is_some() {
            let mut byte = [0u8; 1];
            std::io::stdin().read_exact(&mut byte).ok();
        }
    }

    #[test]
    fn trial_proof_and_original_live_child_are_required_to_switch_slots() {
        use crate::{
            readiness::{encode_response, Error as ReadinessError},
            trial_supervisor::{Error as TrialError, PreparedTrial},
        };
        use std::{process::Stdio, time::{Duration, Instant}};

        for mode in ["good", "exited", "short", "suffix", "late"] {
            let f = Fixture::new();
            let mut store = f.initialize();
            store.stage(payload("1.1.0", 5), 15).unwrap();
            let start = Instant::now();
            let wait = Duration::from_secs(5);
            let trial = PreparedTrial::begin(&mut store, start, wait).unwrap();
            assert_eq!(trial.plan().slot, Slot::B);
            let frame = encode_response(trial.challenge());
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "state_store::tests::supervised_trial_waiting_child"])
                .env("ANILIB_TEST_WAIT_ON_STDIN", "1")
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().unwrap();
            if mode == "exited" {
                drop(child.stdin.take());
                assert!(child.wait().unwrap().success());
            }
            let mut bound = trial.bind(&mut child);
            bound.push(start, &frame[..7]).unwrap();
            if mode != "short" {
                bound.push(start, &frame[7..]).unwrap();
            }
            if mode == "suffix" {
                assert!(matches!(bound.push(start, &[0]), Err(TrialError::Readiness(ReadinessError::Response))));
            }
            let now = if mode == "late" { start + wait } else { start };
            let result = bound.finish_at_eof(now);
            match mode {
                "good" => assert!(result.is_ok()),
                "exited" => assert!(matches!(result, Err(TrialError::Exited))),
                "short" => assert!(matches!(result, Err(TrialError::Readiness(ReadinessError::Eof)))),
                "suffix" => assert!(matches!(result, Err(TrialError::Readiness(ReadinessError::Response)))),
                "late" => assert!(matches!(result, Err(TrialError::Readiness(ReadinessError::Clock)))),
                _ => unreachable!()
            }
            drop(child.stdin.take());
            assert!(child.wait().unwrap().success());
            drop(store);
            let mut reopened = f.open();
            assert!(!reopened.recover_interrupted().unwrap());
            let expect = if mode == "good" { (Slot::B, "1.1.0") } else { (Slot::A, "1.0.0") };
            assert_eq!(reopened.active().unwrap(), (expect.0, &version(expect.1)));
        }
    }

    // Fixture-only readiness after a required local profile round trip.
    // Neither the updater protocol nor a window appearing establishes this;
    // the actual Tauri app has not been wired to send this signal.
    const TRIAL_PROFILE: &[u8] = br#"{"version":1}"#;
    const TRIAL_ROUND_TRIP: &[u8] = b"fixture-ready-v1";

    fn check_trial_fixture_profile() -> io::Result<()> {
        let profile = fs::read("fixture-settings.json")?;
        if profile != TRIAL_PROFILE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "fixture settings not ready"));
        }
        let mut out = OpenOptions::new().write(true).create_new(true).open("fixture-roundtrip")?;
        out.write_all(TRIAL_ROUND_TRIP)?;
        out.sync_all()?;
        drop(out);
        if fs::read("fixture-roundtrip")? != TRIAL_ROUND_TRIP {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "fixture round trip failed"));
        }
        Ok(())
    }

    // Binary stderr is reserved for the private inherited response in this
    // fixture only; the normal test harness prints progress to stdout.
    #[test]
    fn readiness_pipe_child() {
        use crate::readiness::encode_response;
        let Ok(mode) = std::env::var("ANILIB_TEST_PRIVATE_PIPE_MODE") else { return };
        let mut nonce = [0u8; 16];
        let mut input = io::stdin().lock();
        input.read_exact(&mut nonce).unwrap();
        if mode == "wrong" { nonce[0] ^= 1; }
        let profile_ready = !mode.starts_with("profile-") || check_trial_fixture_profile().is_ok();
        let send_proof = mode != "empty" && profile_ready;
        {
            #[cfg(unix)]
            let mut pipe = {
                use std::os::fd::FromRawFd;
                // SAFETY: this test child is spawned with a dedicated stderr
                // pipe; no code accesses stderr after transferring ownership.
                unsafe { File::from_raw_fd(2) }
            };
            #[cfg(windows)]
            let mut pipe = {
                use std::os::windows::io::{FromRawHandle, RawHandle};
                #[link(name = "kernel32")]
                unsafe extern "system" { fn GetStdHandle(which: u32) -> RawHandle; }
                // SAFETY: no borrowed memory is passed; the child is spawned
                // with an anonymous stderr pipe owned by this fixture.
                let handle = unsafe { GetStdHandle(-12i32 as u32) };
                assert!(!handle.is_null() && handle as usize != usize::MAX);
                // SAFETY: take ownership of this exact inherited handle only;
                // nothing else in the test child reuses or closes stderr.
                unsafe { File::from_raw_handle(handle) }
            };
            let proof = encode_response(&nonce);
            if send_proof {
                pipe.write_all(&proof[..7]).unwrap();
            }
            if send_proof && !matches!(mode.as_str(), "truncated" | "held-pipe") {
                pipe.write_all(&proof[7..]).unwrap();
            }
            if mode == "suffix" { pipe.write_all(&[0]).unwrap(); }
            pipe.flush().unwrap();
            if matches!(mode.as_str(), "held-pipe" | "held-full-pipe") {
                // The parent can read a prefix or the full proof, but this
                // child never sends EOF while alive.
                let _ = input.read_exact(&mut [0u8; 1]);
                return;
            }
        } // EOF on the real response pipe, not an artificial parent event.
        if mode != "exited" {
            let _ = input.read_exact(&mut [0u8; 1]);
        }
    }

    #[test]
    fn slot_child_proves_readiness_over_its_real_inherited_pipe() {
        use crate::{
            readiness::{Error as ReadinessError, RESPONSE_BYTES},
            trial_supervisor::{Error as TrialError, PreparedTrial},
        };
        use std::{process::{Child, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};

        struct Reap(Child);
        impl Drop for Reap {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let modes = ["good", "wrong", "suffix", "exited", "empty", "truncated", "held-pipe", "held-full-pipe", "reader-disconnect", "reader-error", "exited-open-queue",
                     "profile-ready", "profile-invalid", "profile-write-blocked"].into_iter()
            .chain(cfg!(windows).then_some("blocked-rollback"))
            .chain(cfg!(windows).then_some("blocked-confirm"));
        for mode in modes {
            let unicode_path = matches!(mode, "good" | "reader-error") || mode.starts_with("profile-");
            let fixture = if unicode_path {
                Fixture::with_prefix("AniLib пробная версия")
            } else {
                Fixture::new()
            };
            let mut store = fixture.initialize();
            let active = store.slot_path(Slot::A).unwrap();
            let inactive = store.slot_path(Slot::B).unwrap();
            for (path, marker) in [(&active, b"good"), (&inactive, b"next")] {
                fs::create_dir(path).unwrap();
                fs::write(path.join("marker"), marker).unwrap();
            }
            let source = std::env::current_exe().unwrap();
            let name = if unicode_path {
                std::ffi::OsStr::new("AniLib Проверка.exe")
            } else {
                source.file_name().unwrap()
            };
            fs::copy(&source, active.join(name)).unwrap();
            fs::copy(&source, inactive.join(name)).unwrap();
            store.stage(payload("1.1.0", 5), 15).unwrap();
            let trial = PreparedTrial::begin(&mut store, Instant::now(), Duration::from_secs(15)).unwrap();
            assert_eq!(trial.plan().slot, Slot::B);
            let child_mode = match mode {
                "blocked-rollback" => "wrong",
                "reader-disconnect" | "reader-error" | "blocked-confirm" => "good",
                "exited-open-queue" => "exited",
                other => other,
            };
            let trial_profile = fixture.0.join("профиль пробы");
            fs::create_dir(&trial_profile).unwrap();
            let original_profile: &[u8] = if mode == "profile-invalid" { b"invalid profile" } else { TRIAL_PROFILE };
            fs::write(trial_profile.join("fixture-settings.json"), original_profile).unwrap();
            if mode == "profile-write-blocked" {
                fs::create_dir(trial_profile.join("fixture-roundtrip")).unwrap();
            }
            let spawned = Command::new(inactive.join(name))
                .current_dir(&trial_profile)
                .args(["--exact", "state_store::tests::readiness_pipe_child"])
                .env("ANILIB_TEST_PRIVATE_PIPE_MODE", child_mode)
                .stdin(Stdio::piped()).stderr(Stdio::piped()).stdout(Stdio::null())
                .spawn();
            let original_pid = spawned.as_ref().ok().map(Child::id);
            let (trial, original_child) = trial.record_spawn_result(spawned).unwrap();
            let mut child = Reap(original_child);
            assert_eq!(Some(child.0.id()), original_pid);
            child.0.stdin.as_mut().unwrap().write_all(trial.challenge()).unwrap();
            let mut private_response = child.0.stderr.take().unwrap();
            let (tx, rx) = mpsc::channel();
            let (prefix_tx, prefix_rx) = mpsc::channel();
            let reader = thread::spawn(move || {
                if matches!(mode, "held-pipe" | "held-full-pipe") {
                    let len = if mode == "held-full-pipe" { RESPONSE_BYTES } else { 7 };
                    let mut initial = vec![0; len];
                    private_response.read_exact(&mut initial).unwrap();
                    prefix_tx.send(initial).unwrap();
                }
                let mut bytes = Vec::with_capacity(RESPONSE_BYTES + 1);
                let result = private_response.take((RESPONSE_BYTES + 1) as u64).read_to_end(&mut bytes);
                let _ = tx.send(result.map(|_| bytes));
            });
            if matches!(mode, "held-pipe" | "held-full-pipe") {
                let bytes = prefix_rx.recv_timeout(Duration::from_secs(8)).expect("initial private pipe bytes");
                let expected = crate::readiness::encode_response(trial.challenge());
                let len = if mode == "held-full-pipe" { RESPONSE_BYTES } else { 7 };
                assert_eq!(bytes, expected[..len]);
                assert!(matches!(
                    rx.recv_timeout(Duration::from_millis(150)), Err(mpsc::RecvTimeoutError::Timeout)
                ), "the child's private endpoint must still be open");
                assert!(child.0.try_wait().unwrap().is_none());
                let bound = trial.bind(&mut child.0);
                let (events_tx, events_rx) = mpsc::sync_channel(1);
                events_tx.send(Ok(Some(bytes))).unwrap();
                assert!(matches!(bound.wait_for_response(&events_rx, Duration::from_millis(150)),
                    Err(TrialError::Readiness(ReadinessError::Clock))));
                drop(events_tx);
                assert_eq!(store.active().unwrap(), (Slot::A, &version("1.0.0")));
                // Cancellation is separate from process cleanup. Killing
                // the copied fixture unblocks the transport reader.
                assert!(child.0.try_wait().unwrap().is_none());
                drop(child);
                assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap().is_empty());
                reader.join().unwrap();
                drop(store);
                let mut reopened = fixture.open();
                assert!(!reopened.recover_interrupted().unwrap());
                assert_eq!(reopened.active().unwrap(), (Slot::A, &version("1.0.0")));
                assert_eq!(fs::read(active.join("marker")).unwrap(), b"good");
                assert_eq!(fs::read(inactive.join("marker")).unwrap(), b"next");
                assert!(Command::new(active.join(name))
                    .args(["--exact", "state_store::tests::readiness_pipe_child"])
                    .env_remove("ANILIB_TEST_PRIVATE_PIPE_MODE")
                    .stdout(Stdio::null()).stderr(Stdio::null())
                    .status().unwrap().success());
                continue;
            }
            let bytes = rx.recv_timeout(Duration::from_secs(8)).expect("readiness pipe deadline").unwrap();
            reader.join().unwrap();
            if matches!(mode, "exited" | "exited-open-queue") {
                let until = Instant::now() + Duration::from_secs(3);
                loop {
                    if child.0.try_wait().unwrap().is_some() { break; }
                    assert!(Instant::now() < until, "fixture child did not exit");
                    thread::sleep(Duration::from_millis(10));
                }
            }
            let journal = fixture.0.join(STATE);
            let started_bytes = fs::read(&journal).unwrap();
            #[cfg(windows)]
            let sharing_guard = matches!(mode, "blocked-rollback" | "blocked-confirm").then(|| {
                use std::os::windows::fs::OpenOptionsExt as _;
                // Permit reads for the compare-before-publish check, but
                // deny deletion/replacement until the scan handle closes.
                OpenOptions::new().read(true).share_mode(0x1).open(&journal).unwrap()
            });
            if mode == "blocked-confirm" {
                // The copied fixture sent its private proof and closed that
                // endpoint, but it is still alive on the control pipe.
                assert!(child.0.try_wait().unwrap().is_none());
            }
            let outcome = if mode == "exited-open-queue" {
                // Even with a full valid frame waiting, this intentionally
                // open reader queue provides neither an EOF nor a disconnect.
                let (events_tx, events_rx) = mpsc::sync_channel(2);
                events_tx.send(Ok(Some(bytes))).unwrap();
                let outcome = trial.bind(&mut child.0)
                    .wait_for_response(&events_rx, Duration::from_secs(2));
                drop(events_tx);
                outcome
            } else if matches!(mode, "good" | "reader-disconnect" | "reader-error" | "blocked-confirm") {
                let (events_tx, events_rx) = mpsc::sync_channel(2);
                events_tx.send(Ok(Some(bytes))).unwrap();
                if matches!(mode, "good" | "blocked-confirm") {
                    events_tx.send(Ok(None)).unwrap();
                } else if mode == "reader-error" {
                    events_tx.send(Err(io::Error::other("test reader stopped before EOF"))).unwrap();
                }
                drop(events_tx);
                trial.bind(&mut child.0).wait_for_response(&events_rx, Duration::from_secs(2))
            } else {
                let mut bound = trial.bind(&mut child.0);
                if matches!(mode, "empty" | "profile-invalid" | "profile-write-blocked") {
                    assert!(bytes.is_empty());
                } else {
                    if mode == "truncated" {
                        assert_eq!(bytes.len(), 7);
                    }
                    let result = bound.push(Instant::now(), &bytes);
                    if matches!(child_mode, "wrong" | "suffix") {
                        assert!(matches!(result, Err(TrialError::Readiness(ReadinessError::Response))));
                    } else {
                        result.unwrap();
                    }
                }
                bound.finish_at_eof(Instant::now())
            };
            match mode {
                "good" | "profile-ready" => outcome.unwrap(),
                "exited" | "exited-open-queue" => assert!(matches!(outcome, Err(TrialError::Exited))),
                "reader-disconnect" => {
                    assert!(matches!(outcome, Err(TrialError::Transport(ref error))
                        if error.kind() == io::ErrorKind::UnexpectedEof));
                    assert_eq!(store.active().unwrap(), (Slot::A, &version("1.0.0")));
                }
                "reader-error" => {
                    assert!(matches!(outcome, Err(TrialError::Transport(ref error))
                        if error.kind() == io::ErrorKind::Other
                        && error.to_string() == "test reader stopped before EOF"));
                    assert_eq!(store.active().unwrap(), (Slot::A, &version("1.0.0")));
                }
                "empty" | "truncated" | "profile-invalid" | "profile-write-blocked" => {
                    assert!(matches!(outcome, Err(TrialError::Readiness(ReadinessError::Eof))));
                    assert_eq!(store.active().unwrap(), (Slot::A, &version("1.0.0")));
                }
                "blocked-rollback" | "blocked-confirm" => {
                    assert!(matches!(outcome, Err(TrialError::Journal(Error::Io(_)))));
                    assert_eq!(fs::read(&journal).unwrap(), started_bytes);
                    assert_eq!(store.active().unwrap(), (Slot::A, &version("1.0.0")));
                }
                _ => assert!(matches!(outcome, Err(TrialError::Readiness(ReadinessError::Response)))),
            }
            drop(child);
            drop(store);
            assert_eq!(fs::read(trial_profile.join("fixture-settings.json")).unwrap(), original_profile);
            let round_trip = trial_profile.join("fixture-roundtrip");
            match mode {
                "profile-ready" => assert_eq!(fs::read(round_trip).unwrap(), TRIAL_ROUND_TRIP),
                "profile-write-blocked" => assert!(round_trip.is_dir()),
                _ => assert!(!round_trip.exists()),
            }
            let mut reopened = fixture.open();
            #[cfg(windows)]
            if matches!(mode, "blocked-rollback" | "blocked-confirm") {
                assert!(matches!(reopened.recover_interrupted(), Err(Error::Io(_))));
                assert_eq!(fs::read(&journal).unwrap(), started_bytes);
                drop(sharing_guard);
                assert!(reopened.recover_interrupted().unwrap());
            }
            assert!(!reopened.recover_interrupted().unwrap());
            let commits = matches!(mode, "good" | "profile-ready");
            let version = version(if commits { "1.1.0" } else { "1.0.0" });
            let active_slot = if commits { Slot::B } else { Slot::A };
            assert_eq!(reopened.active().unwrap(), (active_slot, &version));
            assert_eq!(fs::read(active.join("marker")).unwrap(), b"good");
            assert_eq!(fs::read(inactive.join("marker")).unwrap(), b"next");
            // Run the slot actually selected by the reopened journal. In the
            // good case this is B, not the original slot A.
            let selected = reopened.slot_path(active_slot).unwrap();
            assert!(Command::new(selected.join(name))
                .args(["--exact", "state_store::tests::readiness_pipe_child"])
                .env_remove("ANILIB_TEST_PRIVATE_PIPE_MODE")
                .stdout(Stdio::null()).stderr(Stdio::null())
                .status().unwrap().success());

            if mode == "good" {
                // The next stage targets A. Simulate a real spawn failure
                // without replacing a file or running an installer.
                assert_eq!(reopened.stage(payload("1.2.0", 6), 15).unwrap(), Slot::A);
                let next = PreparedTrial::begin(
                    &mut reopened, Instant::now(), Duration::from_secs(15)
                ).unwrap();
                assert_eq!(next.plan().slot, Slot::A);
                let missing = active.join("no-second-candidate.exe");
                let error = match next.record_spawn_result(Command::new(missing).spawn()) {
                    Err(error) => error,
                    Ok((trial, child)) => {
                        drop(Reap(child));
                        let _ = trial.cancel();
                        panic!("disposable missing slot unexpectedly launched");
                    }
                };
                assert!(matches!(error, TrialError::Spawn(e) if e.kind() == io::ErrorKind::NotFound));
                drop(reopened);
                let mut restored = fixture.open();
                assert!(!restored.recover_interrupted().unwrap());
                assert_eq!(restored.active().unwrap(), (Slot::B, &version));
                assert!(matches!(restored.stage(payload("1.2.0", 6), 15),
                    Err(Error::Plan(PlanError::Replay))));
                assert_eq!(fs::read(active.join("marker")).unwrap(), b"good");
                assert_eq!(fs::read(selected.join("marker")).unwrap(), b"next");
                assert!(Command::new(restored.slot_path(Slot::B).unwrap().join(name))
                    .args(["--exact", "state_store::tests::readiness_pipe_child"])
                    .env_remove("ANILIB_TEST_PRIVATE_PIPE_MODE")
                    .stdout(Stdio::null()).stderr(Stdio::null())
                    .status().unwrap().success());
            }
        }
    }

    #[test]
    fn closing_interrupted_trial_reaps_only_its_child_and_recovers_on_reopen() {
        use crate::{readiness::RESPONSE_BYTES, trial_supervisor::PreparedTrial};
        use std::{process::{Child, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};

        struct Reap(Child);
        impl Drop for Reap {
            fn drop(&mut self) {
                if !matches!(self.0.try_wait(), Ok(Some(_))) {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
        }
        fn spawn_slot(path: &Path) -> io::Result<Child> {
            Command::new(path)
                .args(["--exact", "state_store::tests::readiness_pipe_child"])
                .env("ANILIB_TEST_PRIVATE_PIPE_MODE", "held-full-pipe")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
        }

        let fixture = Fixture::with_prefix("AniLib прерванная проверка");
        let mut store = fixture.initialize();
        let active = store.slot_path(Slot::A).unwrap();
        let inactive = store.slot_path(Slot::B).unwrap();
        let source = std::env::current_exe().unwrap();
        let name = std::ffi::OsStr::new("AniLib Проверка.exe");
        for (slot, marker) in [(&active, b"good"), (&inactive, b"next")] {
            fs::create_dir(slot).unwrap();
            fs::copy(&source, slot.join(name)).unwrap();
            fs::write(slot.join("marker"), marker).unwrap();
        }
        // Use an independent copy as a sentinel. It is intentionally waiting
        // for its own input and must not be targeted by trial cleanup.
        let mut sibling = Reap(spawn_slot(&active.join(name)).unwrap());
        store.stage(payload("1.1.0", 5), 15).unwrap();
        let trial = PreparedTrial::begin(&mut store, Instant::now(), Duration::from_secs(15)).unwrap();
        let (trial, child) = trial.record_spawn_result(spawn_slot(&inactive.join(name))).unwrap();
        let mut child = Reap(child);
        assert_ne!(child.0.id(), sibling.0.id());
        let expected = crate::readiness::encode_response(trial.challenge());
        child.0.stdin.as_mut().unwrap().write_all(trial.challenge()).unwrap();

        let mut endpoint = child.0.stderr.take().unwrap();
        let (proof_tx, proof_rx) = mpsc::sync_channel(1);
        let (closed_tx, closed_rx) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            let mut proof = [0; RESPONSE_BYTES];
            let initial = endpoint.read_exact(&mut proof).map(|()| proof);
            if proof_tx.send(initial).is_ok() {
                let _ = closed_tx.send(endpoint.read(&mut [0u8; 1]));
            }
        });
        assert_eq!(proof_rx.recv_timeout(Duration::from_secs(8)).unwrap().unwrap(), expected);
        assert!(matches!(closed_rx.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)));
        assert!(child.0.try_wait().unwrap().is_none());

        // Simulate interruption before any commit/rollback. Only drop the
        // original private control endpoint; graceful EOF stops that child.
        drop(trial);
        drop(child.0.stdin.take());
        assert_eq!(closed_rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), 0);
        reader.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "trial child did not exit after EOF");
            thread::sleep(Duration::from_millis(15));
        };
        assert!(status.success());
        assert!(sibling.0.try_wait().unwrap().is_none(), "unrelated process was stopped");
        drop(store);

        let mut recovered = fixture.open();
        assert!(recovered.recover_interrupted().unwrap());
        assert!(!recovered.recover_interrupted().unwrap());
        assert_eq!(recovered.active().unwrap(), (Slot::A, &version("1.0.0")));
        assert_eq!(fs::read(active.join("marker")).unwrap(), b"good");
        assert_eq!(fs::read(inactive.join("marker")).unwrap(), b"next");
    }

    #[test]
    fn confirmation_changes_active_slot_on_disk() {
        let f = Fixture::new();
        let mut a = f.initialize();
        a.stage(payload("1.1.0", 5), 15).unwrap();
        a.start_trial().unwrap();
        assert!(matches!(a.confirm(&version("1.0.2")), Err(Error::Plan(PlanError::InvalidActivation))));
        a.confirm(&version("1.1.0")).unwrap();
        drop(a);
        let mut b = f.open();
        assert!(!b.recover_interrupted().unwrap());
        assert_eq!(b.active().unwrap(), (Slot::B, &version("1.1.0")));
        assert_eq!(b.inactive().unwrap(), Slot::A);
    }

    #[test]
    fn staged_updates_resume_across_reopen_and_rotate_both_slots() {
        let fixture = Fixture::new();
        let mut initial = fixture.initialize();
        let slot_a = initial.slot_path(Slot::A).unwrap();
        let slot_b = initial.slot_path(Slot::B).unwrap();
        fs::create_dir(&slot_a).unwrap();
        fs::create_dir(&slot_b).unwrap();
        let marker_a = slot_a.join("fixture-marker");
        let marker_b = slot_b.join("fixture-marker");
        fs::write(&marker_a, b"release A").unwrap();
        fs::write(&marker_b, b"release B").unwrap();

        assert_eq!(initial.stage(payload("1.1.0", 5), 15).unwrap(), Slot::B);
        drop(initial);

        let mut reopened = fixture.open();
        let staged = fs::read(fixture.0.join(STATE)).unwrap();
        assert!(!reopened.recover_interrupted().unwrap());
        assert_eq!(fs::read(fixture.0.join(STATE)).unwrap(), staged);
        assert_eq!(reopened.active().unwrap(), (Slot::A, &version("1.0.0")));
        let launch = reopened.start_trial().unwrap();
        assert_eq!((launch.slot, launch.version), (Slot::B, version("1.1.0")));
        reopened.confirm(&version("1.1.0")).unwrap();
        drop(reopened);

        let mut next = fixture.open();
        assert_eq!(next.active().unwrap(), (Slot::B, &version("1.1.0")));
        assert_eq!(next.inactive().unwrap(), Slot::A);
        // Only the test host prepares the inactive image. The journal does
        // not write either slot's contents or choose arbitrary paths.
        fs::write(&marker_a, b"second release A").unwrap();
        assert_eq!(next.stage(payload("1.2.0", 6), 15).unwrap(), Slot::A);
        drop(next);

        let mut final_trial = fixture.open();
        assert!(!final_trial.recover_interrupted().unwrap());
        assert_eq!(final_trial.active().unwrap(), (Slot::B, &version("1.1.0")));
        let launch = final_trial.start_trial().unwrap();
        assert_eq!((launch.slot, launch.version), (Slot::A, version("1.2.0")));
        final_trial.confirm(&version("1.2.0")).unwrap();
        drop(final_trial);

        let final_state = fixture.open();
        assert_eq!(final_state.active().unwrap(), (Slot::A, &version("1.2.0")));
        assert_eq!(final_state.inactive().unwrap(), Slot::B);
        assert_eq!(fs::read(marker_a).unwrap(), b"second release A");
        assert_eq!(fs::read(marker_b).unwrap(), b"release B");
    }

    #[test]
    fn interrupted_second_update_recovers_the_last_confirmed_slot() {
        let fixture = Fixture::with_prefix("AniLib второй запуск");
        let mut store = fixture.initialize();
        let a = store.slot_path(Slot::A).unwrap();
        let b = store.slot_path(Slot::B).unwrap();
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("marker"), b"initial A").unwrap();
        fs::write(b.join("marker"), b"confirmed B").unwrap();
        assert_eq!(store.stage(payload("1.1.0", 5), 15).unwrap(), Slot::B);
        assert_eq!(store.start_trial().unwrap().slot, Slot::B);
        store.confirm(&version("1.1.0")).unwrap();
        assert_eq!(store.active().unwrap(), (Slot::B, &version("1.1.0")));

        // Only the test host prepares the inactive slot, not the journal.
        fs::write(a.join("marker"), b"unconfirmed A").unwrap();
        assert_eq!(store.stage(payload("1.2.0", 6), 15).unwrap(), Slot::A);
        drop(store);
        assert_eq!(fixture.child("interrupted-after-rotation").code(), Some(73));

        let mut reopened = fixture.open();
        assert!(reopened.recover_interrupted().unwrap());
        assert_eq!(reopened.active().unwrap(), (Slot::B, &version("1.1.0")));
        let recovered = fs::read(fixture.0.join(STATE)).unwrap();
        assert!(!reopened.recover_interrupted().unwrap());
        assert!(matches!(reopened.stage(payload("1.2.0", 6), 15),
                         Err(Error::Plan(PlanError::Replay))));
        assert_eq!(fs::read(fixture.0.join(STATE)).unwrap(), recovered);
        assert_eq!(fs::read(a.join("marker")).unwrap(), b"unconfirmed A");
        assert_eq!(fs::read(b.join("marker")).unwrap(), b"confirmed B");
        assert_eq!(reopened.stage(payload("1.2.1", 7), 15).unwrap(), Slot::A);
        assert_eq!(reopened.active().unwrap(), (Slot::B, &version("1.1.0")));
    }

    #[test]
    fn refuses_to_initialize_or_replace_changed_or_malformed_record() {
        let f = Fixture::new();
        assert!(matches!(StateStore::open(&f.0, Channel::Stable), Err(Error::Missing)));
        let mut store = f.initialize();
        let path = f.0.join(STATE);
        let original = fs::read(&path).unwrap();
        drop(store);
        assert!(matches!(StateStore::initialize(&f.0, Channel::Stable, version("1.0.0"), 4), Err(Error::Existing)));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(matches!(StateStore::open(&f.0, Channel::Experimental), Err(Error::InvalidRecord)));
        store = f.open();
        fs::write(&path, b"changed while locked").unwrap();
        assert!(matches!(store.stage(payload("1.1.0", 5), 15), Err(Error::Changed)));
        assert_eq!(fs::read(&path).unwrap(), b"changed while locked");
        drop(store);
        assert!(matches!(StateStore::open(&f.0, Channel::Stable), Err(Error::InvalidRecord)));
        assert!(matches!(StateStore::initialize(&f.0, Channel::Stable, version("1.0.0"), 4), Err(Error::Existing)));
        assert_eq!(fs::read(&path).unwrap(), b"changed while locked");
    }

    #[cfg(windows)]
    #[test]
    fn windows_share_conflict_preserves_committed_record() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let f = Fixture::new();
        let mut store = f.initialize();
        let path = f.0.join(STATE);
        let original = fs::read(&path).unwrap();
        // FILE_SHARE_READ with neither WRITE nor DELETE. Reads can still
        // verify the committed bytes, but Windows must decline replacement.
        let read_only_open = OpenOptions::new().read(true).share_mode(0x1).open(&path).unwrap();
        assert!(matches!(store.stage(payload("1.1.0", 5), 15), Err(Error::Io(_))));
        assert_eq!(fs::read(&path).unwrap(), original);
        drop(read_only_open);
        assert_eq!(store.stage(payload("1.1.0", 5), 15).unwrap(), Slot::B);
    }

    #[cfg(windows)]
    #[test]
    fn windows_blocked_trial_confirmation_recovers_last_confirmed_slot() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let f = Fixture::with_prefix("AniLib занятый журнал");
        let mut store = f.initialize();
        let a = store.slot_path(Slot::A).unwrap();
        let b = store.slot_path(Slot::B).unwrap();
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("marker"), b"first A").unwrap();
        fs::write(b.join("marker"), b"confirmed B").unwrap();
        assert_eq!(store.stage(payload("1.1.0", 5), 15).unwrap(), Slot::B);
        assert_eq!(store.start_trial().unwrap().slot, Slot::B);
        store.confirm(&version("1.1.0")).unwrap();

        fs::write(a.join("marker"), b"unconfirmed A").unwrap();
        assert_eq!(store.stage(payload("1.2.0", 6), 15).unwrap(), Slot::A);
        assert_eq!(store.start_trial().unwrap().slot, Slot::A);
        let path = f.0.join(STATE);
        let started = fs::read(&path).unwrap();
        let deny_rename = OpenOptions::new().read(true).share_mode(0x1).open(&path).unwrap();
        assert!(matches!(store.confirm(&version("1.2.0")), Err(Error::Io(_))));
        assert_eq!(store.active().unwrap(), (Slot::B, &version("1.1.0")));
        assert_eq!(fs::read(&path).unwrap(), started);
        drop(deny_rename);
        drop(store);

        let mut reopened = f.open();
        assert!(reopened.recover_interrupted().unwrap());
        assert!(!reopened.recover_interrupted().unwrap());
        assert_eq!(reopened.active().unwrap(), (Slot::B, &version("1.1.0")));
        assert!(matches!(
            reopened.stage(payload("1.2.0", 6), 15),
            Err(Error::Plan(PlanError::Replay))
        ));
        assert_eq!(fs::read(a.join("marker")).unwrap(), b"unconfirmed A");
        assert_eq!(fs::read(b.join("marker")).unwrap(), b"confirmed B");
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_slot_symlink_cannot_change_existing_state() {
        let f = Fixture::new();
        let mut store = f.initialize();
        let path = f.0.join(STATE);
        let original = fs::read(&path).unwrap();
        std::os::unix::fs::symlink(".", f.0.join("slot-b")).unwrap();
        assert!(matches!(store.stage(payload("1.1.0", 5), 15), Err(Error::UnsafePath)));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}
