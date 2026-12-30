# Release Signing Setup

## Update Signing Key (minisign)

In-app updates are verified with an Ed25519 minisign key pair.

- GitHub secret name: `UPDATE_SIGNING_KEY`. Its value is the full contents of the unencrypted minisign secret key file.
- The public key is compiled into `crates/nexus-update/src/lib.rs`.
- Store the private key securely outside the repository. Never commit it.
- In `.github/workflows/release.yml`, both `build-macos` and `create-release` run fail-closed preflight checks and abort the release if `UPDATE_SIGNING_KEY` is missing.
- When set, `create-release` runs `tools/update-feed` to build `latest.json`, signs `latest.json` and the 9 mapped update assets (macOS Apple Silicon and Intel portable tarballs, Windows x64 and ARM64 installers and portable zips, Linux x64 AppImage and portable tarball, and Linux ARM64 portable tarball), and uploads the `.minisig` files alongside the release.
- `.dmg`, `.deb`, and standalone `-CLI-` archives are not mapped in `latest.json` and do not ship `.minisig` sidecars.
- The workflow writes the secret key to a temporary file with mode `0600` and removes it in an `always()` cleanup step.

## Platform Code Signing

- **macOS (mandatory in release CI):** `build-macos` fails closed if `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`, `APPLE_ID`, `APPLE_APP_PASSWORD`, or `APPLE_TEAM_ID` is unset. It signs the `.app` bundles, standalone CLI binaries, and `.dmg` containers with Developer ID Application and hardened runtime, notarizes them with Apple, and staples the `.app` and `.dmg` tickets.
- **Windows (conditional in release CI):** `build-windows` runs Authenticode signing (`signtool.exe`, SHA-256 with DigiCert timestamping) only when `WINDOWS_CERT_PFX_BASE64` is configured. When that secret is unset, those two steps are skipped and Windows release builds ship without Authenticode signatures (only `.minisig` update signatures on installers and portable archives).
- **Linux:** AppImage and portable archives carry `.minisig` signatures for the in-app updater; no OS-level code signature is applied.
