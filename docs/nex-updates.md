# Nex updates for Windows

The Nex fork builds for Windows x64. A build made with
`cargo build --release --locked --features nex -p degenview` checks the signed
`nex-v…` releases of `Nexiiv74/degenview`. It uses the same profile location as
DegenView. The portable ZIP from the first Nex release is the one-time switch
to the new feed. Unzip it to a writable folder outside any source checkout,
close the old app and run the new `degenview.exe`.

In **Settings → About**, turn on **Install Nex updates when I quit** to stage
verified updates in the background. The app applies a staged update only when
it finishes a normal quit. The next launch uses the new executable. If a
download is still in progress at exit, the app keeps the current executable.

## One-time GitHub setup

1. Review and merge the setup PR into the fork's `main`. Preserve the merge
   ancestry by choosing **Create a merge commit**.
2. On the fork, enable GitHub Actions and enable the **Nex upstream check**
   workflow under **Actions**. In **Settings → Actions → General**, allow
   GitHub Actions to create pull requests. The workflow declares the
   permissions it needs. It uses the repository's built-in `GITHUB_TOKEN`.
3. In the fork's **Settings → General → Releases**, enable release
   immutability. In your GitHub account, add a signing key and configure Git
   to sign annotated tags. Both the workflow and the app expect the
   fork owner's GitHub noreply address
   `360707028+nexiiv74@users.noreply.github.com`.

[Managing workflows](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/disable-and-enable-workflows)
· [Actions permissions](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository)
· [Immutable releases](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/establish-provenance-and-integrity/prevent-release-changes)
· [Signing Git tags](https://docs.github.com/en/authentication/managing-commit-signature-verification/signing-tags)

## Bringing in upstream releases

**Nex upstream check** runs twice a day and can also be started in **Actions**
from `main`. It verifies the newest published upstream tag, merges that exact
commit into the planned Nex base, tests the updater and saved-profile
compatibility on Windows, builds the release, and launches it with an isolated
profile. The usual PR CI also runs the full library suite on Linux. A separate
job opens a draft PR only when the proposed merge tree matches the tested one.

If the upstream code conflicts or a test fails, open the failed workflow run
and review the log. Resolve the merge on a branch and run the same checks.
Inspect changes to Nex features before merging. Use **Create a merge commit**
for each upstream PR so future runs can see which upstream tags already landed.

## Releasing a tested build

After an upstream PR has been reviewed and merged, update your local `main`
from the fork. Create a signed annotated tag on the reviewed release commit.
Use a tag of the form `nex-v<version>` where `<version>` is the exact
`[package]` version in the commit's `Cargo.toml`. Push only that tag to the
fork. GitHub must report the tag's signature as verified for the address above.

The **Nex Windows release** workflow checks the tag, repeats the tests and
isolated launch on a clean Windows runner, and publishes the tested ZIP and
notes together. Enable release immutability in the fork before publishing.
The workflow verifies that GitHub locked the published release and the app
skips releases that GitHub reports as mutable.
A tag push is the release approval. If the run failed after it created a draft
release, inspect that draft before retrying. You can dispatch the workflow from
`main` for an existing signed tag.

The app ignores releases from the official feed. Nex updates require an
immutable release created by the workflow, a verified Nex tag and a matching
SHA-256 digest. If an upstream merge changes a customization in a way the tests
miss, the PR review is where to catch it.

## Restoring a previous build

An install-on-quit update takes a SQLite snapshot and copies the running
executable to a timestamped folder under
`%APPDATA%\es.nico.degenview\nex-update-backups` before replacing the
executable. If the backup fails, DegenView skips the replacement. Copies
remain available until you remove them.

To roll back, close every DegenView window. Keep a separate copy of the
current profile and executable so you can recover changes made after the
update. Restore the backed-up `degenview.exe` to the install folder. If
you also need to restore the earlier profile, move the current
`degenview.sqlite` and any accompanying `-wal` and `-shm` files out
of the profile directory together, then copy in the snapshot database.
Turn off **Install Nex updates when I quit** while checking a rollback.
