# AniLib offline notice smoke test

This isolated Windows executable loads bundled test assets, not the production
settings window. It contains no updater, installer, account, or release fetch.
Only the hosted Windows job on the signed updater review branch runs it. The
launcher opens a unique disposable WebView2 profile, validates the same-profile
local inspector before inspecting the DOM, and removes the owned profile on exit.

A successful job proves that only the available state shows an informational
notice in that fixture. The probe returns to the available state after
withdrawal, then returns to default, all in the same loaded document.
It does not prove production integration, native
installer behavior, or automatic updates. A missing Windows run is not a pass.

Run the inspector helpers separately with
`node --test ci/offline-notice/probe-webview.node-checks.mjs`. These use Node's
test runner, not the desktop Vitest suite; the Windows job runs both.
