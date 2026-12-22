# Security Policy

## Supported versions

Security fixes are applied to the latest published release only.

| Version | Status |
| --- | --- |
| `0.1.0` (current `main`, `versionCode 44`, arm64-v8a) | Supported |
| Older builds (lower `versionCode`) | Not supported — update to the latest release |

The installed `versionCode` is logged in `rust-crash.log` (`LAUNCHER`/`START`
lines) and shown on the entry screen so a report can be matched to an exact
APK build.

## Reporting a vulnerability

Please report suspected vulnerabilities privately through GitHub Security
Advisories:

1. Open <https://github.com/itsthazg/studlume/security/advisories/new> (or the
   repository's **Security → Report a vulnerability** tab).
2. Include the affected `versionCode`, device/Android version where relevant,
   reproduction steps or a proof-of-concept, impact, and any relevant logs
   (remove personal information first).

Do not open public issues, pull requests or discussions for undisclosed
vulnerabilities. This is a volunteer project with no bug bounty; reports are
triaged on a best-effort basis, and coordinated disclosure is appreciated.

## Scope

In scope:

- The Rust application and native library (`src/`, including
  `src/android_gles.rs` shader/binding patches, crash logging and graphics API
  preference persistence).
- The Android wrapper (`android/app/src/main/java/...`,
  `AndroidManifest.xml`, `build.gradle`, resources).
- Repository build/release automation (`.github/workflows/android.yml`,
  Gradle files, dependency configuration).
- Release signing and secret handling in CI. No keystore, password, API key or
  other secret is stored in the repository; signing material is injected from
  GitHub Actions secrets.

Out of scope for this repository (report upstream instead, though we welcome a
heads-up if it affects StudLume):

- Vulnerabilities in Bevy, wgpu, Avian3D, Android Gradle Plugin or the Android
  platform and drivers themselves.
- Issues that require an already-compromised device, root, or physical access
  to an unlocked device.
- Social engineering, denial of service by resource exhaustion on a local
  device, or findings from automated scanners without a demonstrated impact.

## Security posture

- **No Android permissions**: the manifest declares no permissions.
- **Offline**: the app makes no network requests and downloads no game or
  executable code at runtime.
- **No data collection**: no accounts, ads, analytics, purchases, telemetry or
  personal data collection.
- **No game files bundled**: only the free-license assets inventoried in
  [`docs/ASSETS.md`](docs/ASSETS.md) are packaged.
- **Release signing**: CI release builds use a dedicated release keystore
  supplied only through encrypted GitHub Actions secrets and fail back to the
  debug key when the secrets are absent; release APKs are arm64-v8a only.

This document describes the current engineering scope and reporting process,
not a legal certification or compliance guarantee.
