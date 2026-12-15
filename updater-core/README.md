# AniLib updater core

Reusable Rust verification and launch planning for two separate Windows products. An optional transport can check release metadata; the app does **not** download installers, apply updates, show update prompts, or launch a trial through this crate. The standalone prototype can write its private journal only when invoked explicitly. User-facing auto-update must stay off until trusted keys, a release signer, and the platform launcher are connected and verified.

## Publisher protocol (format 1)

- Compile the channel, exact case-sensitive Windows installer basename, and a 32-byte Ed25519 **public** key into the relevant product. Do not derive these from a GitHub API response. A missing key returns `Disabled`.
- Stable accepts only ordinary SemVer and tags `vX.Y.Z`. Experimental accepts only `X.Y.Z-experimental.N` (`N > 0`) and tags `gpui-vX.Y.Z-experimental.N`. Build metadata, generic prereleases and user-selected URL overrides are not accepted.
- Fetch two files from the relevant release: bounded UTF-8 JSON and a separate raw 64-byte Ed25519 signature. Sign the exact ASCII bytes `AniLib/update-manifest/v1` followed by one NUL byte and the exact JSON bytes. Never reformat signed JSON while publishing or downloading. A signing key belongs in an approved release environment, not in this repository. Release accounts and keys should be scoped separately for the two channels.
- Recorded installation metadata must seed the highest accepted release sequence with the installed release's sequence. Increase the publisher sequence monotonically per channel. Manual reinstallation must not silently reset a retained high-water record.
- JSON requires precisely `schema` (1), `channel` (`stable` or `experimental`), `version`, `tag`, `sequence`, `issued_at` and `expires_at` (UTC Unix seconds, maximum 31-day lifetime), `asset_name`, `asset_url`, `asset_bytes`, `asset_sha256` (64 lowercase hex characters). Metadata can be refreshed by the publisher before expiry; expiry is a fail-closed check and is not an installer expiry.
- Asset URL is exactly `https://github.com/Nopass0/anilib-desktop/releases/download/<tag>/<approved-name>`: alternate scheme, host, repo, path, query, or asset are unsupported. Stable and experimental should use different unversioned asset names in addition to different tags. Only the approved installer should be offered.
- The download wrapper must use HTTPS and enforce redirect policy separately: validate every redirect, only admit known GitHub asset CDN hosts over HTTPS, disallow credentials/private destinations, cap streaming bytes at the signed size, and disallow external overrides. Even then, do not accept bytes until the complete SHA-256 and exact length are verified. The core performs no redirects or requests.

## Windows launcher integration

1. Call `InstallState::restore` on a protected, atomically stored launcher record after restart; use `new` only on trusted first install. A missing or corrupt record of an existing install must fail closed rather than wiping anti-replay state.
2. Verify the detached manifest and show the available update only after validation. Preserve the ordinary running application's data and provide a cancel path. Revalidate after stale metadata/clock expiry.
3. Download to a unique inactive private staging area, enforce the length while streaming, sync it, and call `verify_payload` on the exact candidate. Do not replace or reopen the path by untrusted name after validation. On Windows enforce user-only persistence, reject reparse points, and serialize updates with an instance lock.
4. Prepare an immutable inactive app slot without replacing the working slot. The OS launcher, rather than the verification crate, owns unpacking/installing, restricted child execution, atomic Windows state replacement, retry/timeout, and filesystem durability. A normal replacement-mode NSIS install by itself is **not** this A/B path.
5. Sample the trusted local UTC clock after byte verification and pass the epoch seconds to `stage`. A manifest is valid from issuance (inclusive) until expiry (exclusive); refusing it never advances the installed high-water mark. A later launch of an already durably accepted trial uses its local journal, not the expired remote offer. Serialize and durably store the result of `stage`. On the launch supervisor's next attempt, persist `start_trial` before spawning the trial. Only after an application-specific startup handshake tied to that process/launch attempt and version should the supervisor persist `confirm`. A missing handshake, failed child, or interrupted launch restores the known-good app via `rollback`. Never migrate the previous version's shared user data in place before confirmation. Both the highest sequence and highest accepted version survive rollback so a failed release doesn't repeatedly launch.
6. Deliver the updater only after signer, metadata, Windows install/restart/locked file paths and restart-after-failure have passed real end-to-end tests.

The signed manifest is separate from Authenticode: it protects update validation inside the product but does not remove SmartScreen warnings from an unsigned installer.

## Tests

```sh
cargo test --locked --manifest-path updater-core/Cargo.toml
```

Tests use synthetic byte fixtures, a disposable signature key, and isolated persisted state. The publisher CLI test checks that a mismatched pinned key leaves no output directory and that a detached release pair is accepted from issuance (inclusive) to expiry (exclusive), with the key-free verifier leaving its inputs unchanged. They also verify that expiry after a long download or a clock before issuance leaves the journal and both slots untouched. They exercise wrong signer and tampering, cross-channel and URL rejection, replay/downgrade, expiry, size/hash mismatch, and rollback after a recorded failed trial. No real release keys or accounts are used.

## Offline publisher and release validation

The optional `anilib-release` tool does not create keys, contact GitHub, or upload assets. Build it with `cargo build --locked --release --features publisher --bin anilib-release` in this directory. The installer producer must supply the exact public asset basenames:

| Product | Tag | Windows asset |
|---|---|---|
| Stable desktop | `vX.Y.Z` | `AniLib-Setup.exe` |
| GPUI experimental | `gpui-vX.Y.Z-experimental.N` | `AniLib-GPUI-Nightly-Setup.exe` |

The signer requires the corresponding existing Ed25519 PKCS#8 **DER** private key in protected local storage, specified by setting `ANILIB_UPDATE_SIGNING_KEY_FILE` to its path. Do not export key bytes in the environment variable, put them in shell history, pass them via CLI args, store them in the checkout, or make them available to PR workflows. If necessary, convert an existing approved key to DER using your organization's controlled signing host and existing key management process; this tool cannot use an HSM directly. Use a separate key for each channel. Store each raw 32-byte public key as one 64-character lowercase hex line and distribute it through the trusted client build configuration; do not fetch trust roots from unsigned release metadata. If exporting a public key from tooling that emits DER SubjectPublicKeyInfo, confirm the algorithm is RFC 8410 Ed25519 (OID `1.3.101.112`) and extract the actual 32-byte BIT STRING value, not the whole DER or a fingerprint.

```text
anilib-release sign stable 1.3.0 14 ISSUED_UTC EXPIRES_UTC path/to/AniLib-Setup.exe stable-public.hex new-output-dir
anilib-release verify stable 1.2.0 13 CURRENT_UTC path/to/AniLib-Setup.exe stable-public.hex new-output-dir/update-v1.json new-output-dir/update-v1.sig
```

Use UTC epoch seconds and the retained installed release's sequence, not metadata provided by a remote download. Start with the final installer bytes **after** installer signing or packaging changes; sign output is reproducible for identical installer, exact operator timestamps, sequence, version, and signing key. Successful output is a new directory containing `update-v1.json` and raw 64-byte `update-v1.sig`. The tool never overwrites an existing output or file. Validate both files and the exact installer before uploading all three to the corresponding release; discard incomplete output after any failure. Verification needs neither the private key nor the signing-key environment variable. Never upload PKCS#8, build secret files, or test fixture keys.

### Key rotation

There is deliberately no trust-on-first-use or automatic key replacement in format 1. Distribute a newer manually installed client that embeds the new key through an independently authenticated operator channel, or implement an audited keyset rollover protocol first. Roll to a higher version and sequence for the same release channel. Confirm the new client verifies a test publication and that the old client rejects the new signer. For intentional non-emergency rollout, the old key can authenticate a genuine transition release containing the replacement client before it is retired, but an old compromised key cannot be used to establish replacement trust. Remove a suspected key from use immediately, disable update policy as appropriate, and communicate independently verified manual install guidance; old binaries with that key remain at risk until replaced.

### Windows launcher scope

The [Tauri updater](https://v2.tauri.app/plugin/updater/) supports signed MSI/NSIS artifacts but does not provide this crate's requested app-specific trial startup/automatic A/B rollback; its [Windows implementation](https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/updater/src/updater.rs) invokes the installer. [Microsoft MSIX App Installer](https://learn.microsoft.com/en-us/windows/msix/app-installer/update-settings) can manage packages, activation-time update checks, and developer-enabled downgrades, but its documented options are not an app-specific health handshake. Neither is a drop-in restricted A/B launcher. Keep the staged-slot and recovery policy separate and validate it on Windows rather than treating installer exit success as application health.

### Persisted A/B record prototype

`state_store::StateStore` is a prototype on Unix and Windows with Rust 1.89 or newer. The host must create a private, per-product directory first; the Unix prototype rejects group/other permissions, and **Windows ACL creation and verification are not provided**. Provision an owner-only ACL before calling the store. Do not use a shared/network/attacker-writable directory, or place the root under untrusted path ancestors. Metadata symlink/reparse checks are defense-in-depth, not a defense against malicious concurrent renames by someone with write access. The only slot names are `slot-a` and `slot-b`; a version or manifest cannot select a filesystem path.

- Keep the cooperative single-writer OS lock for all transitions. Do not remove or replace its standalone `rollback-state.lock`. A contender fails closed without trying to break it.
- Run `initialize` only for a real fresh install. It publishes a synced complete sibling using an exclusive hard-link name, so an existing record, including a corrupt one, is never truncated. The directory must support hard links. `open` never repairs or recreates a missing, malformed or foreign-channel record.
- Write replacements to an exclusive same-directory temporary file, flush its bytes, close it, and use same-directory namespace replacement. Never delete the committed record to retry a failed replace. On Unix the parent directory is also synced; a post-replace sync error marks the session unusable and requires reopening it. On Windows only the sibling file itself is synced in this prototype, **not the parent directory**; abrupt power loss, antivirus/sharing effects, rename behavior on the supported filesystem, and permissions still need native validation and policy. No power-loss guarantee or enabled installer is claimed.
- After staging, persist `start_trial` before launch. A fresh process calls `recover_interrupted` before retrying; this preserves the previous slot and rejection of the failed release. A trusted launcher may call `confirm` only with its own successful health proof. The prototype never creates, deletes or executes an application file. Restrict use to a controller process; do not expose these operations to remote calls or untrusted IPC.

Linux process tests simulate unclean exit by starting a child, persisting `Started`, skipping destructors via process exit, and reopening from the parent. They prove release of the OS lock, retention of both installed markers, old-slot selection, anti-replay survival, successful state replacement, and refusal to clobber an existing malformed record.

A separate persisted fixture checks normal shutdown after staging but before launch. Reopening keeps the staged trial without switching the active slot. Two confirmed test versions rotate A → B → A while retaining the untouched marker in each slot; only the test host writes those markers. This is journal coverage, not an installed-app upgrade. A subsequent fixture confirms B, starts a second trial in A in another process, then stops that process before confirmation. Recovery keeps the last confirmed B, preserves both fixture slots and rejects the consumed sequence; only a newer candidate may be staged.

The [native Windows test job](https://github.com/Nopass0/anilib-desktop/actions/runs/48972602641/job/150626619746) ran the sharing-conflict and real copied-slot process fixtures at `faad66e`: 37 all-feature and 24 default-feature tests passed. The fixtures verify journal replacement fails without activating or abandoning a slot while the sharing handle is held. After the handle closes, restart recovery selects the known-good slot exactly once. These are temporary test directories with synthetic executables. They do not validate the installed application's ACL, the installer, antivirus behavior, or power-loss durability.

### Optional update discovery

The `discovery` feature exposes a typed, transport-agnostic selector. It does not perform HTTP by itself and is not connected to the application.

1. Construct `Listing::begin` from the trusted product configuration. A missing embedded key disables discovery without making any request. Pass `next_request()` to an HTTP transport that enforces the rules below.
2. Hand each raw response stream to `read_response`; it validates HTTP 200, identity Content-Encoding, declared length (when present) and the request-specific stream bound. Supply the HTTPS response's validated pagination state to `ingest`. The next page URL is generated by the crate, never followed from a header. At most four 20-entry pages, 256 KiB each, are allowed; excess or ambiguous listings return no offer and must not silently fall back to another version.
3. Use `choose` with the current local rollback state. The newest published matching channel version must have exactly one uploaded `update-v1.json`, `update-v1.sig`, and exact product installer at the canonical repository asset paths. An incomplete or unsigned newest release blocks an older offer. Only fetch the two small metadata requests at this stage. Limits are the advertised exact sizes, with ceilings of 16 KiB for JSON and 64 bytes for the detached signature.
4. Call `PendingOffer::verify` with the two bounded metadata responses, trusted UTC time and current local state. Only the returned `VerifiedRelease` may be shown as an available update. It requires a valid signature and matching tag, version, installer size and URL. Before later installation, also refresh stale metadata and verify the exact installer bytes, stage/launch under the platform supervisor, and wait for a health confirmation.

Transport integration requirements: HTTPS with certificate verification, anonymous GET, fixed GitHub API version header, a nonsecret user agent, identity encoding and automatic redirects off. Listing must not redirect. Parse pagination strictly: only the presence of a structurally valid `rel="next"` from the HTTPS response informs the bounded pager, never a destination to fetch. The canonical GitHub asset request can redirect only under an explicitly validated policy: at most one approved HTTPS release-asset CDN destination, exact known official hosts (no wildcard or suffix checks), no credentials, fragment, custom port, IP literals, or private destinations, and no cookies or authorization forwarded. Validate this policy on a real Windows HTTP runner before enabling it; do not guess a CDN list or add an insecure fallback when delivery settings change. Configure connection/body timeouts, cancellation, and a low retry/rate-limit budget. Keep the signed redirect query out of logs. On malformed HTTP, blocked/rate-limited responses, unsafe redirect, incomplete listing, or any failed verification, keep the current app and show no actionable offer.

Fixtures verify stable/experimental isolation, pagination and body limits, exact names/URLs, no unsigned fallback, and rejection of both tampered and validly signed but mismatched metadata. They do not exercise live GitHub, DNS or a system HTTP client.

#### Optional blocking HTTPS adapter

Build with `--features discovery-http` and call `discovery_http::check_for_update(trust, installed)` on a dedicated background thread (not Tokio or UI thread). It uses exact reqwest 0.12.28 with Rustls/WebPKI, without proxies, cookies, authorization, request retries, HTTP decompression or automatic redirects. The release list uses only the canonical original GitHub repository, anonymous GET, explicit identity encoding and GitHub REST version 2022-11-28; pagination links are checked, never traversed. The allowlist has just one asset delivery host, `release-assets.githubusercontent.com`. Only a 302/307 from a canonical metadata asset may use that host, with one absolute HTTPS hop and strict authority, no custom ports or credentials, no fragment, and a signed query that is not logged or forwarded beyond the pinned CDN request. CDN or API policy changes cause no offer rather than a more permissive fallback. A network response cannot introduce any installer fetch.

Budget the call as at most a 25-second check, with up to 8 seconds per request and a 3-second connect timeout; no immediate retries. A recognized 403/429 rate limit returns an optional bounded Retry-After hint. Reuse one `CheckSchedule` in the dedicated worker: a completed request enforces a 15-minute minimum and a bounded Retry-After may extend this to one hour. Deferred calls make no requests. It never starts discovery on its own or persists across app restarts. Keep verification errors out of actionable UI. The transport does not operate if no trusted public key is configured, if the installation channel is foreign, or if it is already in an update trial. Tests exercise URL/redirect policy, pagination parsing, response headers/rate handling and no-key disabling offline. Live redirect/certificate behavior and Windows network integration still need validation before enabling this in release clients.

### Startup readiness before A/B promotion

The standalone core can validate one versioned, fixed-length response carrying
a fresh OS-random challenge. It consumes bounded byte chunks within a monotonic
deadline; truncation/EOF, stale attempts and malformed responses fail closed.
This is not an app health check or an installer. A future supervisor must launch
the exact candidate, retain its original OS handle, give its child a dedicated
inherited channel, check the child remains healthy, and only then confirm its
journal. Never pass the challenge in arguments, environment, logs or shared
files. A response alone does not authorize changing the active slot.

## Bind readiness to the trial child

`trial_supervisor::PreparedTrial` persists the started record before spawn.
The trusted launcher then binds the original `Child`, not a PID. Promotion
requires one exact response, EOF on that private endpoint, and a successful
nonblocking liveness check on the same handle. A trailing byte, truncation,
expired clock, or exited child keeps the previous active slot. Journal errors
are returned rather than treating either update outcome as known.

Tests use real child process handles and deliberately supply response chunks
and EOF as separate events. The installed launcher must still deliver the
challenge privately, enforce the transport deadline, stop faulty children
and their descendants, and recover interrupted trials on restart. A state
transition is not a guarantee of continued health after commit. User-facing
updates remain disabled.

The process fixture also copies the test executable into both temporary slots,
launches the intended inactive copy, and exchanges a challenge over private
inherited stdin and stderr pipes. It accepts a live child only with a complete
response and closed response pipe. Wrong proofs, trailing bytes, empty or truncated pipe responses, and a child
that has already exited leave the old slot selected. Both slot markers remain
intact and the previous executable is launched again after each test. This
is isolated test code only: it neither installs software nor activates the
updater in the Tauri application.

The native Windows fixture also keeps the started journal open with read-only
sharing after a bad response from a copied trial executable. Both the
supervised rollback and a retry after reopening must report the sharing
failure without changing the committed bytes or the active slot. After
releasing the handle, restart recovery must succeed exactly once, and the
original executable must still start. This is a temporary test layout, not an
installed AniLib update or an installer guarantee.

The copied-slot fixture covers two children that keep the inherited response
pipe open: one writes a prefix and the other writes the exact full proof. The caller cancels without fabricating
an EOF, then separately reaps the child and completes the reader. Reopening
the journal still selects the known-good executable. This test does not
implement the Windows launcher's production timeout policy.

A separate interrupted-trial fixture closes the original child's private
input without committing the journal. It verifies the response reader sees
EOF, the trial child exits gracefully, and a concurrently running copy of
the known-good slot remains alive. Reopening recovers the previous slot
exactly once. This is a fixture for the launcher's cleanup contract, not
installed Windows rollback or production activation.

The trial supervisor can wait on a bounded queue driven by the inherited
readiness pipe. The caller can shorten (but never extend) the original
monotonic deadline. An exact response without an explicit EOF, a
disconnected reader, or a held-open pipe never activates the trial slot.
A copied-slot fixture also supplies a reader I/O error after a full proof:
it reports the transport failure and reopens on the known-good slot.
The success, reader failure and interrupted-trial fixtures launch copied
executables from private paths containing spaces and Cyrillic in both the
installation-directory fixture and the executable filename. This exercises
path handling on the test platform, not an installed update.
A nonblocking check of the original process handle between short idle
waits allows rollback once the trial exits, even when the reader is
still connected and an otherwise valid response is already queued.
The launcher must still own process/pipe cleanup; this prototype does not
install or launch the actual desktop app.

Before enabling updates, test a real Windows installation in an isolated
profile under the same non-administrator account that will run AniLib:
verify the installation directory and state have the intended private ACL,
use an authenticated channel and the exact signed installer bytes, and
exercise a healthy trial plus one failed trial and restart rollback. Keep
the known-good installation usable without network access. Neither the
temporary-slot proof nor a successful installer exit satisfies this gate.

The prototype can record a trusted launch failure before reading readiness.
A missing candidate executable cancels the started trial immediately when the
caller passes the OS spawn result to `record_spawn_result`. If the journal
itself cannot be updated, the journal error takes precedence so the caller
can stop and recover after restart. This does not enable installed updates.


The copied-slot readiness fixture also exercises the original child handle
returned by the spawn accounting step. On Windows it checks both an invalid
response and a valid response when journal replacement is denied by a held
read-only handle. A valid response alone must not change the committed slot;
recovery is verified after that handle closes. This is not a live installer
or verification of an installed release.

For a future status panel, `VerifiedRelease::notice_at` projects only the
channel and version. Pass the current trust policy, UTC time and installed
state at display time; key or channel changes, expiry, a pending trial, and
already accepted versions suppress old metadata. The notice has no installer
URL or authority to download. This does not wire a UI or enable updates.

### Stable Settings presentation fixture

`UpdateNotice` serializes only the verified channel and version. An offline
fixture is compared against a release signed with the disposable test key,
including the absent result at the expiry boundary. The Stable Settings view
accepts this display-only projection and never provides a link, a download
button or an installation command. Normal routes pass no notice: no production
verifier, signing key, discovery or automatic update is enabled by this change.
