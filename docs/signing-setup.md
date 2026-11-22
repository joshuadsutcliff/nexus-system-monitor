# Release signing setup

## Update signing key

In-app updates are verified with a minisign key pair.

- GitHub secret name: `UPDATE_SIGNING_KEY`. Its value is the full contents of the unencrypted minisign secret key file.
- The public key is compiled into `crates/nexus-update/src/lib.rs`.
- The private key's canonical home is the homelab secrets file. Never commit it.
- `release.yml` skips the feed steps when the secret is not set. When it is set, the `create-release` job builds `latest.json`, signs it and every mapped asset with `tools/update-feed`, and uploads the `.minisig` files with the release.
- The workflow writes the key to a temporary file with mode 600 and deletes it in an `always()` step.
