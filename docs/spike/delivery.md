# Delivery-path spike (Phase 0, step 3)

Date: 2026-11-29. Homebrew tested locally: 7.0.16. Status: designed and partly
proven locally. **The workflow has not been run. Nothing is published.**

Question: can a macOS app without Apple notarization be published by GitHub
Actions and installed with Homebrew from our own tap on a clean macOS runner,
then launched?

## Decision

Use the default path: **a formula in `yontrack/homebrew-switchyard`, with
prebuilt bottles for arm64 and Intel on GitHub Packages (ghcr.io)**. The
formula installs `Switchyard.app` into its keg and exposes a `switchyard`
wrapper on `PATH`. The app is launched with `open`.

The cask on GitHub Pages stays as the paper fallback, below.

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

On the formula path (expected, to be confirmed by the first run):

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

- CI builds a signed `Switchyard-X.Y.Z-arm64.zip` and `-x86_64.zip`, publishes
  them to the `gh-pages` branch or a Pages artifact at
  `https://yontrack.github.io/switchyard/dl/...`.
- Tap gets `Casks/switchyard.rb`: `version`, `arch arm: "arm64", intel:
  "x86_64"`, `url`, per-arch `sha256`, `app "Switchyard.app"`, `depends_on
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
| `macos-15-intel` | x86_64 | bottle build, verify |
| `macos-26` | arm64 | verify (newer OS than the bottle) |
| `macos-26-intel` | x86_64 | available, not used |

Intel risk: GitHub says Intel macOS runners end after the macOS 15 image is
retired in fall 2027 (changelog, via search; another source says August
2027; the runner-images page lists no date). Plan on losing Intel CI builds
then. Intel bottles would have to be cross-built on arm64 (`-arch x86_64`)
or dropped. Decide before the first real release.

Bottles are built on the oldest image (macOS 15) so `arm64_sequoia` and
`sequoia` bottles exist. Whether Homebrew 7 pours a `sequoia` bottle on macOS 26
is tested by the `macos-26` verify leg. Older OS versions (Sonoma and earlier)
would fall to source builds and need Xcode command line tools and `clang`.

## How the workflow works

`.github/workflows/spike-delivery.yml`, `workflow_dispatch` only.

1. `prepare` (read only): renders the formula from
   `packaging/placeholder/homebrew/switchyard.rb.in`. The source URL is the
   GitHub source archive for the commit SHA, not a Release asset. Version is
   `VERSION.<run number>` (spike only, so reruns are distinct).
2. `build` (read only, matrix arm64 and Intel): creates a local tap, installs
   with `--build-bottle` (the formula's `install` compiles and ad hoc signs
   the app), optionally re-signs the keg with Developer ID and notarizes,
   runs `brew test` and `verify.sh`, then `brew bottle --json
   --root-url=https://ghcr.io/v2/yontrack/switchyard`.
3. `publish` (`packages: write`): fails first if `TAP_PUSH_TOKEN` is missing.
   Taps the real tap, places the formula, runs `brew pr-upload --no-commit`
   (merge the bottle block, upload with skopeo to
   `ghcr.io/yontrack/switchyard/switchyard`, pin `manifest_sha256`), then
   commits and pushes `Formula/switchyard.rb` to the tap with `TAP_PUSH_TOKEN`.
4. `verify` (read only, matrix): clean runner, assert not tapped and not
   installed, `brew tap`, `brew install --force-bottle yontrack/switchyard/switchyard`,
   assert `poured_from_bottle` in the receipt, run `verify.sh` (signature,
   no quarantine attribute, direct run, launch through `open`), run `switchyard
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

## Not proven until the workflow runs

- That a bottle can be created from a `--no-git` local tap and pushed with
  `brew pr-upload` using only the workflow's `GITHUB_TOKEN`. I read the
  uploader: it sets the image source annotation to
  `https://github.com/yontrack/switchyard/blob/...` (the root URL's repo), so
  the package should link to the source repo, which is what lets `GITHUB_TOKEN`
  with `packages: write` publish. This needs confirming.
- `skopeo` installs from Homebrew on `macos-15` and `brew pr-upload` runs
  without extra gems or developer-mode prompts.
- The signature survives `brew bottle` and pouring (no cleaner strip, no
  relocation). `skip_clean` and `cellar :any_skip_relocation` should do it.
- No quarantine attribute after pouring, and `open` launches without a dialog.
- A bottle built on `macos-15` is poured on `macos-26`.
- `brew install` by fully qualified name works without `brew trust`.
- `brew upgrade` from a second version. Not in this spike. Add it when the
  first release workflow exists.
- Developer ID signing and notarization (no secrets exist).
- The `brew audit --strict` result for the formula (informational step).
- That the source archive checksum stays stable. GitHub does not guarantee
  byte-stable archives for a commit. If it drifts, a user who builds from
  source (no bottle for their OS) fails the checksum. The tap would be fixed by
  re-rendering the formula.

## Owner checklist before the first run

Nothing below has been done. The agent did not and cannot do any of it.

1. **Approve the new package** `ghcr.io/yontrack/switchyard/switchyard` (a
   container package, created by the first successful `brew pr-upload`). No
   other package, no repository, no tag, no Release and no Pages site are
   created.
2. **Create a token for pushing to the tap** and store it as the Actions
   secret `TAP_PUSH_TOKEN` in `yontrack/switchyard`: a fine-grained personal
   access token (or a GitHub App installation token), resource owner
   `yontrack`, repository access only `yontrack/homebrew-switchyard`,
   permission Contents: Read and write (Metadata: Read is implicit), a short
   expiry. The org may need to allow fine-grained tokens. No other scope.
3. **Check org package settings**: Actions may publish packages, and members
   or the workflow may make a package public (org Settings, Packages).
4. **Merge the workflow** onto `main` (dispatch workflows run from the default
   branch) and push the commit you want to publish, so the source archive URL
   exists.
5. **Run it once** (`gh workflow run spike-delivery.yml` or the Actions tab).
   `verify` is expected to fail on the first run, because a new ghcr.io
   package is private. Then:
   - set the package `switchyard/switchyard` to **Public**
     (github.com/orgs/yontrack/packages, Package settings, Danger Zone);
   - confirm under "Manage Actions access" that `yontrack/switchyard` has
     Write (needed for later runs);
   - re-run the failed `verify` jobs ("Re-run failed jobs"). Bottles and the
     formula are kept as artifacts for 7 days.
6. Optional, later: add the six signing secrets above to switch to Developer
   ID and notarization. Push protection and the scan jobs are separate work.

Cleanup if the spike is abandoned: delete the package, revert the tap commit,
remove `TAP_PUSH_TOKEN`.

## Risks

- `brew pr-upload` is a hidden developer command. Prefer it for the spike
  because it does manifest pinning; the alternative is to push the OCI layout
  with `skopeo` ourselves, which is more code to own.
- Third-party tap trust is a first-launch hurdle that changed in 2026. The
  README must show the trust-by-qualified-name command.
- `/Applications` is not populated by a formula. A user who wants a Dock icon
  must symlink. If that is unacceptable the cask path needs notarization.
- Ad hoc signatures change on every build, so macOS privacy grants may reset
  after each upgrade.
- Intel runners end in 2027.
- Package visibility and token settings are owner-side and cannot be verified
  by CI.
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

## Result of the first run (2026-11-29)

Run: https://github.com/yontrack/switchyard/actions/runs/46243392921, on commit `7173b7a`.

- `prepare`, `build` (arm64 and x86_64) and `publish` passed. `GITHUB_TOKEN` with `packages: write` was enough to create `ghcr.io/yontrack/switchyard/switchyard`, so no personal token is needed for the upload. `brew pr-upload` worked as the upload mechanism.
- `verify` passed on `macos-15`, `macos-15-intel` and `macos-26`: tap, install from the bottle, launch of the ad hoc signed app, no Gatekeeper step. The `macos-15` arm64 bottle was poured on `macos-26`.
- Two manual steps were needed once, both by the owner:
  1. Create the secret `TAP_PUSH_TOKEN`.
  2. Allow public packages in the organization's package settings, then set the new package to Public. Until then the install failed with HTTP 401. A new package name would need the visibility change again.

Verdict: the default path (formula in the tap, bottles on GitHub Packages, ad hoc signature) works. The cask fallback is not needed.

Still unproven: a real Tauri bundle through the same path, which Phase 1 checks.

## Update: Intel dropped (2026-11-29)

The owner dropped macOS on Intel after the first run. The workflow now builds and verifies Apple silicon only. Mentions of Intel above describe the first run.
