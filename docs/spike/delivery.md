# Delivery-path spike (Phase 0, step 3)

> Record only. The spike workflow and the placeholder app were removed in Phase 4. The real
> release is `.github/workflows/release.yml` with `packaging/macos/` and `packaging/homebrew/`;
> the design and the changes from this spike are in `docs/development.md`, "Releasing".

Date: 2026-11-29. Homebrew tested locally: 7.0.16. Status: **the path works**
with a placeholder app. The workflow ran green once (run 46243392921, commit
`7173b7a`), and the placeholder package and tap formula are published. Apple
silicon only since the owner dropped Intel (commit `2d8d32f`); the trimmed
workflow has not been run again. A real Tauri bundle is unproven.

Question: can a macOS app without Apple notarization be published by GitHub
Actions and installed with Homebrew from our own tap on a clean macOS runner,
then launched?

## Decision

Use the default path: **a formula in `yontrack/homebrew-switchyard`, with
a prebuilt Apple silicon (arm64) bottle on GitHub Packages (ghcr.io)**. The
formula installs `Switchyard.app` into its keg and exposes a `switchyard`
wrapper on `PATH`. The app is launched with `open`.

The cask on GitHub Pages stays as the paper fallback, below. The first run
also built and verified an Intel bottle; Intel was dropped afterwards (see
"Result of the run").

### Why a formula and not a cask

- Docs state casks get quarantined: "Homebrew applies macOS quarantine
  attributes to Cask downloads, so Gatekeeper runs its checks"
  ([Security and Supply Chain][sec]). An ad hoc signed, un-notarized app in a
  cask therefore hits the Gatekeeper wall on first launch.
- Official casks "must also meet the Gatekeeper requirement"
  ([Cask Cookbook][cask], [Acceptable Casks][acc]). Homebrew deprecates and
  removes casks that fail it ([Security and Supply Chain][sec]). That rule is
  written for official taps. The pages I read do not say how a third-party tap
  cask that fails Gatekeeper is treated in Homebrew 7. That is unknown, which
  is a risk in itself.
- A formula's bottle is fetched by Homebrew from ghcr.io as a plain tarball.
  The docs I read describe quarantine only for casks. I expect no quarantine
  attribute on a poured bottle, so Gatekeeper never assesses the app. This is
  an inference, not a documented guarantee. The workflow asserts it (the
  `verify.sh` quarantine check and the launch through `open`).
- Casks cannot be bottled. A formula keeps the brief's default path
  (GitHub Packages only, no GitHub Releases, no Pages).

### Can a formula install a `.app` bundle?

Yes, with limits. The [Formula Cookbook][fc] shows no `.app` install into
`/Applications`, and a formula cannot write outside its keg. What it can do:

- `prefix.install "Switchyard.app"` puts the bundle in the Cellar
  (`$(brew --prefix switchyard)/Switchyard.app`, stable via the `opt` link).
- `bin.write_exec_script prefix/"Switchyard.app/Contents/MacOS/switchyard"`
  gives a `switchyard` command. The cookbook uses this exact pattern for
  binaries inside an `.app`.
- `open "$(brew --prefix switchyard)/Switchyard.app"` launches it through
  Launch Services. `caveats` also tells the user how to symlink it into
  `/Applications` (`ln -sf`). Spotlight and Launchpad will not index a
  Cellar path, so the symlink step is the price of the formula path. The
  launch is by `open` or the `switchyard` command, not by a double-click in
  `/Applications` unless the user links it.
- `skip_clean "Switchyard.app"` is needed. Homebrew's cleaner strips
  executables in the keg, which would break the code signature
  (checked in `cleaner.rb` and `formula.rb` of Homebrew 7.0.16, not in the
  docs pages).

If the symlink step proves unacceptable for the real app, that is the
trigger to switch to the cask path.

## What the user sees

On the formula path (the install and launch below were proven by the run):

```
brew tap yontrack/switchyard
brew install yontrack/switchyard/switchyard   # or: brew trust, then short name
open "$(brew --prefix switchyard)/Switchyard.app"
```

- **Tap trust (new in Homebrew 6.0.0, 2026).** Non-official taps require
  explicit trust by default. "A fully qualified name (`brew install
  user/repository/formula`) trusts only that item. A short name works only
  after you trust the specific item or the whole tap" ([Tap Trust][trust]).
  So the README must give the fully qualified install command, or
  `brew trust yontrack/switchyard` first. `brew tap` alone does not trust
  anything ([Taps][taps]). The workflow uses the fully qualified name in the
  verify job to prove this.
- **No Gatekeeper dialog expected** (see inference above). If a user does get
  one (for example after downloading the app by other means), the macOS 15 and
  later flow is: System Settings, Privacy & Security, "Open Anyway". Right-click
  Open no longer bypasses it. `xattr -dr com.apple.quarantine <app>` removes
  the attribute. These macOS behaviours are from memory and are not verified
  here.
- **Ad hoc signature on Apple silicon**: the app runs because the toolchain
  produces a valid ad hoc signature. `codesign -dv` shows `Signature=adhoc`,
  `TeamIdentifier=not set`. Keychain access groups, entitlements that need a
  team ID, and any macOS privacy grants (TCC) tied to a stable signing identity
  will not persist across upgrades with ad hoc signing, because the signature
  changes on each build. Expect re-prompts after `brew upgrade`. Developer ID
  signing fixes this.

## Fallback design on paper: cask on GitHub Pages

Only if the formula path fails (for example bottles on ghcr.io rejected, or
the `/Applications` symlink unacceptable).

- CI builds a signed `Switchyard-X.Y.Z-arm64.zip`, publishes it to the `gh-pages` branch or a Pages artifact at
  `https://yontrack.github.io/switchyard/dl/...`.
- Tap gets `Casks/switchyard.rb`: `version`, `arch arm: "arm64"`, `url`, `sha256`, `app "Switchyard.app"`, `depends_on
  macos: ">= :monterey"`, `livecheck` pointing at a JSON on Pages.
- Homebrew quarantines the download. An un-notarized app then needs the
  user's manual "Open Anyway" step on first launch, on every upgrade if the
  signature changes. In practice the cask path is only good once Developer ID
  notarization is in place.
- Needs: GitHub Pages enabled (owner approval), the same tap push token, no
  package. Pages is served over HTTPS and counts as an allowed publication
  channel.
- Unproven: how Homebrew 7 treats an ad hoc cask in a third-party tap.

## Pages read (2026-11-29)

- Taps: https://docs.brew.sh/Taps (naming rule, third-party warning, trust per item)
- Tap Trust: https://docs.brew.sh/Tap-Trust (trust required by default since
  Homebrew 6.0.0; `brew trust`; fully qualified name trusts one item;
  `HOMEBREW_NO_REQUIRE_TAP_TRUST` deprecated)
- Bottles: https://docs.brew.sh/Bottles (`--build-bottle`, `brew bottle`,
  `root_url`, `cellar :any_skip_relocation`, `manifest_sha256`)
- Formula Cookbook: https://docs.brew.sh/Formula-Cookbook (`write_exec_script`
  for `.app` binaries, prefix, `depends_on :macos`, `caveats`)
- Cask Cookbook: https://docs.brew.sh/Cask-Cookbook (`app` stanza moves to
  `/Applications`; Gatekeeper requirement for official casks)
- Acceptable Casks: https://docs.brew.sh/Acceptable-Casks (Gatekeeper rule)
- Homebrew Security and Supply Chain: https://docs.brew.sh/Homebrew-Security-and-Supply-Chain
  (quarantine on casks, notarization, deprecation of failing casks)
- Manpage: https://docs.brew.sh/Manpage (`brew bottle --json --merge --write
  --root-url`, `brew trust`). The `brew pr-upload` and GitHub Packages
  environment variables were read from `brew pr-upload --help` and from the
  Homebrew 7.0.16 source under `/opt/homebrew/Library/Homebrew`, because the
  manpage page was cut off. `brew pr-upload` is hidden from the man page and
  is a developer command. Its behaviour can change without notice.
- GitHub-hosted runners: https://docs.github.com/en/actions/reference/runners/github-hosted-runners
  and https://github.com/actions/runner-images (labels below).

Not found in the docs: any 2026 rule specific to ad hoc signed formula
bottles, or to unsigned casks in third-party taps. The Taps page has no
"2026 changes" section; the 2026 change I found is tap trust.

## Runners (checked 2026-11-29)

| Label | Arch | Use |
|---|---|---|
| `macos-15` | arm64 | bottle build, verify |
| `macos-26` | arm64 | verify (newer OS than the bottle) |

The first run also used `macos-15-intel` (x86_64) and proved an Intel bottle.
The owner then dropped Intel, so the workflow no longer uses it. (GitHub also
announced that Intel macOS runners end in 2027.)

The bottle is built on the oldest image (macOS 15), giving `arm64_sequoia`.
The run showed it is poured on macOS 26 (`macos-26` verify leg). Older OS versions (Sonoma and earlier)
would fall to source builds and need Xcode command line tools and `clang`.

## How the workflow works

`.github/workflows/spike-delivery.yml`, `workflow_dispatch` only.

1. `prepare` (read only): renders the formula from
   `packaging/placeholder/homebrew/switchyard.rb.in`. The source URL is the
   GitHub source archive for the commit SHA, not a Release asset. Version is
   `VERSION.<run number>` (spike only, so reruns are distinct).
2. `build` (read only, matrix of one: arm64): creates a local tap, installs
   with `--build-bottle` (the formula's `install` compiles and ad hoc signs
   the app), optionally re-signs the keg with Developer ID and notarizes,
   runs `brew test` and `verify.sh`, then `brew bottle --json
   --root-url=https://ghcr.io/v2/yontrack/switchyard`.
3. `publish` (`packages: write`): fails first if `TAP_PUSH_TOKEN` is missing.
   Taps the real tap, places the formula, runs `brew pr-upload --no-commit`
   (merge the bottle block, upload with skopeo to
   `ghcr.io/yontrack/switchyard/switchyard`), then
   commits and pushes `Formula/switchyard.rb` to the tap with `TAP_PUSH_TOKEN`.
4. `verify` (read only, matrix): clean runner, assert not tapped and not
   installed (`macos-15` and `macos-26`), `brew tap`, `brew install --force-bottle yontrack/switchyard/switchyard`,
   assert `poured_from_bottle` in the receipt, run `verify.sh` (signature,
   no quarantine attribute (the script exits 1 if it is set), direct run, launch
   through `open`), run `switchyard
   --version`.

Signing is switched by secrets, not by editing the workflow:

| Secret | Purpose |
|---|---|
| `MACOS_CERTIFICATE_P12_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY` | all three present: re-sign the keg app with Developer ID, hardened runtime, timestamp |
| `NOTARY_APPLE_ID`, `NOTARY_TEAM_ID`, `NOTARY_PASSWORD` | all three present as well: notarize and staple |

Without them the ad hoc signature is kept. The scripts are
`packaging/placeholder/sign.sh` and `notarize.sh`. The `.p12` is imported into
a throwaway keychain that is deleted in an `always()` step.

Pinned actions (looked up from the tags with `gh api`, 2026-11-29):

| Action | Tag | SHA |
|---|---|---|
| `actions/checkout` | v7.0.1 | `3d3c42e5aac5ba805825da76410c181273ba90b1` |
| `actions/upload-artifact` | v7.0.2 | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` |
| `actions/download-artifact` | v8.0.2 | `9000827ccba6bdab643e8b6fd33ac0654aef8333` |

## Placeholder app

`packaging/placeholder/`: a 30-line C program in a minimal `.app` bundle
(`src/main.c`, `Info.plist.in`, `build.sh`). It prints
`switchyard-placeholder <version>` and exits 0. With `--marker PATH` it writes
a file, so a launch through `open` is assertable headlessly.

I chose C over a Tauri 2 window for three reasons. Rust is not installed on
this machine and installing it would modify files outside the repository, so
a Tauri placeholder could not be built and checked locally. A Tauri build adds
several minutes to a job and needs a window server the runner may not give.
And the delivery properties under test (bundle, ad hoc signature, bottle
relocation, no quarantine, `open`) do not depend on the framework. The cost is
that the real app's size, dependencies and `build.rs` signing are not
exercised. That test belongs to Phase 1, when the real app exists.

## Proven locally (this machine, arm64, macOS 26)

- `build.sh 0.0.0 <dir>` builds the app, `clang` with `-Wall -Werror`.
- Ad hoc signature valid: `codesign -dv` shows `Signature=adhoc`,
  `TeamIdentifier=not set`, `flags=0x2(adhoc)`.
- `verify.sh`: direct run prints `switchyard-placeholder 0.0.0`; launch through
  `open` writes the marker; no quarantine attribute on a locally built app.
- `actionlint` 1.7.12: clean. `shellcheck`: clean.
- `brew style` on the rendered formula: no formula-specific offenses. Four
  generic offenses (Sorbet sigils, class docs, frozen string literal) appear
  only because the file was checked outside a tap path.

## Result of the run (2026-11-29)

Run: https://github.com/yontrack/switchyard/actions/runs/46243392921, on commit `7173b7a`.

- `prepare`, `build` (arm64 and, in that run, x86_64) and `publish` passed.
  `GITHUB_TOKEN` with `packages: write` was enough to create
  `ghcr.io/yontrack/switchyard/switchyard`, so no personal token is needed for
  the upload. `brew pr-upload` worked as the upload mechanism.
- `verify` passed on `macos-15`, `macos-15-intel` and `macos-26`: tap, install
  from the bottle, launch of the ad hoc signed app, no Gatekeeper step. The
  `macos-15` arm64 bottle was poured on `macos-26`. So the signature survives
  `brew bottle` and pouring, no quarantine attribute was set, and fully
  qualified install worked without a separate `brew trust`.
- Two one-time steps were needed, both by the owner:
  1. Create the secret `TAP_PUSH_TOKEN` in `yontrack/switchyard`: a
     fine-grained token, resource owner `yontrack`, access only to
     `yontrack/homebrew-switchyard`, Contents: Read and write, short expiry.
  2. Allow public packages in the organization's package settings, then set
     the new package to Public. Until then the install failed with HTTP 401. A
     new package name needs the visibility change again.

Verdict: the default path (formula in the tap, bottles on GitHub Packages, ad
hoc signature) works. The cask fallback is not needed.

After the run the owner dropped macOS on Intel. The workflow was trimmed to
Apple silicon (commit `2d8d32f`: one build leg, verify on `macos-15` and
`macos-26`) and has **not been re-run**. The published tap formula still
carries the Intel `sequoia:` bottle from that first run. It is harmless
(Apple silicon installs use `arm64_sequoia`) and is replaced at the next
publish.

## Not proven

- A real Tauri bundle through the same path. Phase 1 checks size,
  dependencies and `build.rs` signing.
- The trimmed (Apple silicon only) workflow itself, since it was not re-run.
- `brew upgrade` from a second version. Add it when the first release
  workflow exists.
- Developer ID signing and notarization (no secrets exist).
- The `brew audit --strict` result for the formula (informational step, not
  reviewed).
- That the source archive checksum stays stable. GitHub does not guarantee
  byte-stable archives for a commit. If it drifts, a user who builds from
  source (no bottle for their OS) fails the checksum. The tap would be fixed by
  re-rendering the formula.

## Spike shortcuts the real release must not copy

- **Formula `url`.** It is a github.com source archive of the commit. It serves
  the bottle build and the source fallback only. The real release formula
  should install a prebuilt, signed artifact, so users and the bottle job need
  no Rust or Node toolchain.
- **`codesign --deep`.** `sign.sh` uses it. Apple discourages it for real
  apps. Replace it with inside-out signing (nested code first, then the
  bundle) for the Tauri bundle.
- **Unpinned `skopeo`.** The `publish` job runs `brew install skopeo`, which
  takes whatever Homebrew serves, while the job holds `packages: write`. That
  is acceptable for a one-off spike on a placeholder, with a short-lived
  `GITHUB_TOKEN` and a single, owner-approved package. The Phase 4 release
  workflow should not install tools this way. It should pin the tool by
  version and checksum, or use a SHA-pinned action, or split the job so the
  upload step is the only one with write access. I did not pick a version
  here, because I did not verify one.
- **`brew pr-upload` and the formula.** `pr-upload --no-commit` merges the
  `bottle do` block (root URL and per-OS `sha256` checksums) into the formula.
  The published formula carries no `manifest_sha256` pin, so do not assume the
  uploader pins it; check this when the release workflow is designed.

## Owner steps (done once for the spike)

The agent did not and cannot do these. Both are complete.

1. Create the secret `TAP_PUSH_TOKEN` (above).
2. Allow public packages at org level, then set the package
   `switchyard/switchyard` to Public (github.com/orgs/yontrack/packages,
   Package settings). Confirm under "Manage Actions access" that
   `yontrack/switchyard` has Write.

Optional, later: add the six signing secrets above to switch to Developer ID
and notarization. Push protection and the scan jobs are separate work.

Cleanup if the spike is abandoned: delete the package, revert the tap commit,
remove `TAP_PUSH_TOKEN`.

## Risks

- `brew pr-upload` is a hidden developer command. It worked for the spike and
  does the bottle-block merge and upload; the alternative is to push the OCI
  layout with `skopeo` ourselves, which is more code to own. Its behaviour can
  change without notice.
- Third-party tap trust is a first-launch hurdle that changed in 2026. The
  README must show the trust-by-qualified-name command.
- `/Applications` is not populated by a formula. A user who wants a Dock icon
  must symlink. If that is unacceptable the cask path needs notarization.
- Ad hoc signatures change on every build, so macOS privacy grants may reset
  after each upgrade.
- Package visibility and token settings are owner-side and cannot be verified
  by CI. A new package name needs the visibility change again.
- Real app: a Tauri build will take longer than the placeholder. The bottle job
  should build outside the formula (or the formula `install` should copy a
  prebuilt, signed artifact) so the formula does not need a Rust and Node
  toolchain. The placeholder compiles inside `install`; that design does not
  scale to the real app and should be revisited in Phase 1.

[trust]: https://docs.brew.sh/Tap-Trust
[taps]: https://docs.brew.sh/Taps
[sec]: https://docs.brew.sh/Homebrew-Security-and-Supply-Chain
[cask]: https://docs.brew.sh/Cask-Cookbook
[acc]: https://docs.brew.sh/Acceptable-Casks
[fc]: https://docs.brew.sh/Formula-Cookbook
