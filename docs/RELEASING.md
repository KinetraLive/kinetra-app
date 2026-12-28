# Releasing Kinetra

Two channels, built by GitHub Actions in `KinetraLive/kinetra-app`, uploaded to Cloudflare R2
(`kinetra-downloads`, served at `https://download.kinetra.live`):

| | Stable | Canary |
|---|---|---|
| Trigger | a tag `vX.Y.Z` on `main` | by hand only (Actions › Canary release › Run workflow, `main` only); no schedule |
| Version | `X.Y.Z` (must equal `tauri.conf.json` `version`) | `X.Y.Z-canary.YYYYMMDD.N` (`X.Y.Z` from `tauri.conf.json`, `N` = the workflow run number) |
| App | Kinetra · `no.rorvikmedieteknikk.kinetra` | Kinetra Canary · `no.rorvikmedieteknikk.kinetra.canary` (own config folder, keychain service `Kinetra Canary`, default output port 7771, canary icon): installs next to stable and never shares sign-in, license or settings |
| `KINETRA_CHANNEL` | `stable` | `canary` (update feed `latest-canary.json`; a beta that ends blocks canary builds) |
| Tests before upload | full suite (fmt, cargo audit, clippy, cargo test, check, vitest, e2e) | fast suite (no e2e; cargo audit too) |
| Update manifest | `updates/latest.json` | `updates/latest-canary.json` |

Platforms: **Windows x64** (NSIS `-setup.exe`; with Tauri v2 the updater installs that same
file, signed by its `.sig`) and **macOS universal** (`.dmg` + updater `.app.tar.gz` + `.sig`). A **canary needs both**: without
the macOS build (failed, or no runner) the publish step stops before uploading anything (`missingBuild`).
For a **stable** release macOS is optional: it goes out with Windows alone when the macOS job fails, and the
manifest then lists Windows only.

## Workflows (`.github/workflows/`)

- `canary.yml`: by hand only, no schedule (refuses any branch but `main`) →
  `build.yml` (channel canary) → `publish.yml`. One publish at a time per channel.
- `stable.yml`: tag `v*` → checks the tag is on `main` and equals the config version → build →
  publish.
- `dry-run.yml`: manual (choose channel) → everything a release does (version, tests, builds,
  signing when secrets exist, checksums, manifests), **uploads nothing**; the files are kept as
  workflow artifacts for 7 days.
- `rollback.yml`: manual (channel, version) → points that channel's manifest and `latest.json`
  back to an existing release (its files are checked first). Never deletes anything.
- `build.yml` (reusable): a test job (Windows) and one build job per platform, in parallel:
  checkout, Node + pnpm (cached), Rust (cached with `Swatinem/rust-cache`),
  `tauri build` with the channel config, updater signing, optional code signing, upload
  as workflow artifacts. Publishing waits for all of them (macOS may fail without stopping it).
  A macOS test job (`cargo test` + `pnpm test` on a macOS runner, for the macOS-only code such
  as the time zone) runs when the repository variable `MACOS_TESTS` is `true` (Settings ›
  Secrets and variables › Actions › Variables); like the macOS build, it doesn't stop a release.
- `publish.yml` (reusable): downloads the artifacts, writes `SHA256SUMS`, uploads the release
  files (immutable), then `releases/<channel>/latest.json`, then the manifest **last**, then
  verifies from `https://download.kinetra.live`.

Logic lives in small Node scripts without dependencies, unit-tested by `pnpm test`:
- `.github/scripts/release-lib.mjs`: the pure parts (versions, file names, notes, the config
  overlay, minisign key ids, `SHA256SUMS`, manifest, `latest.json`, the upload plan, the rollback
  record check); `release.mjs` runs them (`version`, `validate`, `config`, `collect`, `notes`,
  `assemble`, `verify`, `rollback`); `sign-windows.mjs` is Tauri's Windows sign hook (Azure
  Artifact Signing: signtool + Microsoft's signing dlib, prepared by the workflow; see below).
- `scripts/version.mjs`: `pnpm run version:check` / `pnpm run version:set X.Y.Z` (tauri.conf.json,
  Cargo.toml + Cargo.lock, package.json).
- `scripts/canary-icon.mjs` (`pnpm run icon:canary [source.png]`): draws the CANARY band on the
  stable icon in Edge and writes `src-tauri/icons/canary/`. Run it again when the stable icon
  changes.

The canary identity is `src-tauri/tauri.canary.conf.json` (name, identifier, window title,
icons; merged by `tauri build --config`), plus two compile-time defaults from
`KINETRA_CHANNEL=canary` (`core::model::CANARY_BUILD`): output port 7771 for new projects and the
keychain service `Kinetra Canary`. The config folder follows the identifier. The update feed
already follows the channel (`updates.rs`).

## Layout in R2

```
releases/<channel>/<version>/Kinetra_<version>_x64-setup.exe          (canary: Kinetra-Canary_<version>_…)
releases/<channel>/<version>/Kinetra_<version>_x64-setup.exe.sig      (updater signature)
releases/<channel>/<version>/Kinetra_<version>_universal.dmg
releases/<channel>/<version>/Kinetra_<version>_universal.app.tar.gz (+ .sig)
releases/<channel>/<version>/SHA256SUMS
releases/<channel>/<version>/release.json                           (the manifest of this release, for rollback)
releases/<channel>/latest.json                                      (website: direct installer links)
updates/latest.json            (stable updater manifest)
updates/latest-canary.json     (canary updater manifest)
```

- File names never contain spaces (`collect` renames tauri's `Kinetra Canary_…` output), so
  URLs need no escaping.
- Release files: `Cache-Control: public, max-age=31536000, immutable` (a version is never
  overwritten: the upload refuses a version that already exists).
- Manifests and `latest.json`: `Cache-Control: public, max-age=60`.
- Order: files → `SHA256SUMS` → `release.json` → `releases/<channel>/latest.json` →
  `updates/latest*.json`. A client never sees a manifest pointing at missing files.

**Updater manifest** (Tauri v2 static JSON):
```json
{ "version": "0.2.0", "notes": "…", "pub_date": "2026-10-11T12:00:00Z",
  "platforms": {
    "windows-x86_64": { "signature": "<.sig contents>", "url": "https://download.kinetra.live/releases/stable/0.2.0/Kinetra_0.2.0_x64-setup.exe" },
    "darwin-aarch64": { "signature": "…", "url": ".../Kinetra_0.2.0_universal.app.tar.gz" },
    "darwin-x86_64":  { "signature": "…", "url": ".../Kinetra_0.2.0_universal.app.tar.gz" } } }
```
Notes: the version's section in `CHANGELOG.md` (stable), else the tag message; canary: the
`CHANGELOG.md` "Unreleased" section (only what's new since the previous canary).

`history` (added after `pub_date`; Tauri's updater ignores it): the earlier versions' notes,
newest first, `[{ "version", "notes", "pub_date" }]`, at most 19, taken from the manifest that is
out when the release is assembled (`publish.yml` downloads it, `assemble --previous`,
`release-lib.mjs` `feedHistory`). The app's "New update available" dialog lists every version
newer than the one running from it; without it (the first release, an unreadable manifest) the
dialog shows the new version's notes only. A rollback republishes the record's manifest, history
included.

**`releases/<channel>/latest.json`** (website download page):
`{ "channel", "version", "commit", "pub_date", "notes", "files": { "windows": {name, url, sha256, size}, "macos": {…} } }`
(`commit` lets the next canary list the commits since this one).

## Checks

Before uploading:
- the version: a stable tag `vX.Y.Z` equals `tauri.conf.json`, `Cargo.toml` and `package.json`
  (`pnpm run version:check`); the tag is on `main`;
- the tests pass (full suite once for stable; fast suite for canary);
- every expected artifact exists and has a `.sig` (updater); the `.sig` is a minisign signature
  whose key id matches the public key in `tauri.conf.json` (the Tauri v2 CLI has no verify
  command; a wrong key would otherwise only show when a client refuses the update);
- the version doesn't exist in R2 yet.

**Remote control** ships only in builds with `KINETRA_REMOTE=1` (the core: `src-tauri/build.rs`
`kinetra_remote` cfg; the UI: kit.config.js's `$remote` alias). Release builds take it from the
repository variable `KINETRA_REMOTE` (unset = 0) until kinetra-cloud's relay (M6a) is live; set the
variable to 1 then (and add remote control to CHANGELOG's Unreleased notes in the same change).
After each release build `scripts/check-remote-build.mjs` checks the frontend build: no remote
control text without the flag, all of it with it. Local dev (`pnpm tauri dev`, debug builds) and
the e2e suites have it on.

**Cloud backup** works the same way with `KINETRA_CLOUD=1` (the core: the `kinetra_cloud` cfg,
`core::cloud::projects::CLOUD_BUILD`; the UI: the `$cloud` and `$cloud-picker` aliases). Release
builds take it from the repository variable `KINETRA_CLOUD` (unset = 0) until the production API
has cloud projects switched on (kinetra-cloud `KINETRA_CLOUD_ENABLED=true`); set the variable to 1
then (and add cloud backup to CHANGELOG's Unreleased notes in the same change). Without it the app
makes no cloud request and runs nothing for it, and `scripts/check-cloud-build.mjs` checks that
the frontend build has none of its UI (all of it with the flag). Local dev, tests and the UI
harness have it on.

After each release build, `scripts/check-release-overrides.mjs` proves the debug-only test
overrides (the e2e fixture's entitlement override, the template sandbox bypass) aren't in
release builds: `cargo check --release --example release_guard` must fail with exactly their
"doesn't exist" errors, or the job fails.

Release builds carry no source maps, and `scripts/release-rustflags.mjs` remaps the Cargo home,
the Rust sysroot and the checkout in panic locations, so no build machine paths end up in the app.

After uploading: fetch `updates/latest*.json` and the Windows installer from
`https://download.kinetra.live` and compare against `SHA256SUMS` (retries for up to 2 min).

## Secrets (repo › Settings › Secrets and variables › Actions)

| Name | Required | What |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | yes | contents of the updater private key file (`pnpm tauri signer generate`), kept offline and never in the repo |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | yes | contents of `kinetra-updater.key.password` |
| `R2_ACCESS_KEY_ID` | yes (publish) | R2 API token, Object Read & Write on `kinetra-downloads` only |
| `R2_SECRET_ACCESS_KEY` | yes (publish) | its secret |
| `R2_ENDPOINT` | yes (publish) | `https://<account-id>.r2.cloudflarestorage.com` (R2 › Overview › S3 API; not the public bucket URL). `.github/scripts/r2-env.sh` trims stray whitespace or a line break from the three R2 secrets and drops a bucket path, and says what's wrong with the endpoint without showing it |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | optional | Developer ID Application certificate (.p12, base64) and its password |
| `APPLE_SIGNING_IDENTITY` | optional | e.g. `Developer ID Application: Rørvik Medieteknikk (TEAMID)` |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | optional | notarization (app-specific password) |

Without the optional ones the job logs `::warning::` "Windows code signing skipped: no Artifact
Signing variables in the release environment" (or the macOS equivalent) and builds unsigned
installers. Secrets are
only ever passed as environment variables to the steps that need them, never echoed; scripts
never print environment variables.

## Windows code signing (Azure Artifact Signing, OIDC)

The Windows job (`build.yml`) runs in the GitHub environment **`release`** (deployment branches:
`main` and tags `v*`, so a dry run must be started from `main`) and signs in to Azure with OIDC:
`azure/login` exchanges GitHub's token for one of the app registration `kinetra-github-signing` through a
federated credential. There is no client secret. Environment variables (repo › Settings ›
Environments › release › Environment variables; none of them is a secret):

| Name | What |
|---|---|
| `AZURE_TENANT_ID` | Entra tenant (Directory) ID |
| `AZURE_CLIENT_ID` | Application (client) ID of `kinetra-github-signing` |
| `AZURE_SIGNING_ENDPOINT` | the account's regional endpoint, `https://neu.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT` | the Artifact Signing account, `kinetra-signing` |
| `AZURE_SIGNING_PROFILE` | the Public Trust certificate profile, `kinetra-public` |

All five must be set, or the build is unsigned (with the warning above). In Entra ID,
`kinetra-github-signing` › Certificates & secrets › Federated credentials: scenario "Other
issuer", issuer `https://token.actions.githubusercontent.com`, explicit subject
`repo:KinetraLive@340193696/kinetra-app@1413349140:environment:release`, audience
`api://AzureADTokenExchange`. The repository uses GitHub's immutable OIDC subjects (owner and
repository IDs after `@`), so the portal's "GitHub Actions" scenario, which builds
`repo:KinetraLive/kinetra-app:…`, doesn't match (AADSTS700213). The app has the Artifact Signing
Certificate Profile Signer role on the signing account.

The job downloads `Microsoft.ArtifactSigning.Client` from NuGet (version and SHA-256 pinned in
`build.yml`; bump both together), writes the dlib's metadata (Azure CLI credential only) and takes
the code signing access token right after `azure/login`: GitHub's OIDC assertion expires within
minutes, the access token after 60–90, and the signs happen at the end of `tauri build`.

## How to release

**Release notes** (`CHANGELOG.md`; its header has the writing rules: an optional `### Major`
first, then `### New`, `### Changed`, `### Fixed` groups, one short `- ` line per item, `**bold**` for a renamed thing's new name, nothing
internal; the update dialog shows the groups, the bold and web addresses as links,
`updates/notes.ts`; at most 4,000 characters a version, `MAX_NOTES`; a section stops at a
`<!-- full list -->` line, `release-lib.mjs` `highlights`; a stable release shows 15–20
highlights, see Stable below):
"Unreleased" is the next canary's notes and holds only what's new since the canary that is out,
so the update dialog stays short. Write it before each canary; once the canary has shipped,
move its items into "Next stable release" and leave "Unreleased" empty. "Next stable release"
collects everything since the last stable release (canaries never show it).

**Canary:** merge to `main`, then Actions › "Canary release" › Run workflow (branch `main`); a
merge alone never publishes one. It builds, tests, uploads and points
`latest-canary.json` at it (about 15–25 min). The run compares the Unreleased notes with the
published canary's: unchanged or empty notes stop the run, so users never see commit subjects.

**Stable:**
1. Run `cargo audit` in `src-tauri/` and recheck the ignored advisories in
   `src-tauri/.cargo/audit.toml` (Supply chain, below): drop an ignore once its fix is available.
2. Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`
   (`pnpm run version:set 0.2.0` does all three) and add a `## 0.2.0` section to `CHANGELOG.md`
   (the "Next stable release" section, plus "Unreleased" if a change hasn't been in a canary,
   rewritten for it; then start a new empty "Next stable release"). The update dialog gets only
   the highlights: about 15–20 lines in all across New, Changed and Fixed, picked for what users
   notice most, then the plain line "Full changelog: kinetra.live/changelog". Then a
   `<!-- full list -->` line and the full list below it, in the same groups: the release script
   stops at the marker, so the full list stays in `CHANGELOG.md` only. Don't raise the 4,000-character cap (`MAX_NOTES`) to fit more (owner,
   2026-12-18).
3. Merge to `main`.
4. Tag: `git tag -a v0.2.0 -m "Kinetra 0.2.0" && git push origin v0.2.0`.
5. Watch the "Stable release" workflow; it verifies the download at the end.

**Dry run:** Actions › "Dry run" › Run workflow › channel. Download the artifacts from the run to
try the installers.

## How to roll back

Actions › "Rollback" › channel + version (e.g. `0.1.4`). It checks that
`releases/<channel>/<version>/release.json` and the files it lists exist, then writes that
release's manifest to `updates/latest*.json` and its `latest.json` to
`releases/<channel>/latest.json`. Clients on a newer version don't downgrade (the updater only
installs newer versions); new installs and clients on older versions get the rolled-back one. To
undo a rollback, run it again with the newer version. Nothing is ever deleted.

## Rotating secrets

- **R2 keys:** Cloudflare › R2 › Manage API tokens › create a new token (Object Read & Write,
  `kinetra-downloads` only), replace `R2_ACCESS_KEY_ID` / `R2_SECRET_ACCESS_KEY`, run a dry run
  and a canary, then delete the old token.
- **Updater signing key:** rotating it is a release of its own. Generate a new pair
  (`pnpm tauri signer generate -w <path>`), ship a release that still verifies with the OLD key
  but has the NEW public key in `tauri.conf.json` (sign that release with the old key), then
  switch `TAURI_SIGNING_PRIVATE_KEY` / `_PASSWORD` to the new key for every later release. Clients
  that skip that bridge release must reinstall. Keep the old private key offline until no
  supported client depends on it.
- **Azure Artifact Signing:** nothing to rotate (OIDC, no client secret). Renaming the repository,
  the organization or the environment needs a new federated credential with the new subject.
- **Apple:** export the renewed Developer ID certificate as .p12 (base64), replace
  `APPLE_CERTIFICATE` / `APPLE_CERTIFICATE_PASSWORD`; app-specific passwords are revoked and
  replaced at appleid.apple.com (`APPLE_PASSWORD`).

## Supply chain

- Every action is pinned to a full commit SHA with its version in a comment
  (`dtolnay/rust-toolchain` has no releases: a `master` commit, `toolchain: stable` passed in).
  Dependabot (`.github/dependabot.yml`) opens one grouped pull request a week that bumps them;
  review the changelogs it links like any dependency change, and run a dry run before merging a
  major bump.
- R2 keys only reach the publish and rollback jobs; the dry run gets no secrets for assembling.
- macOS uses keyring's `apple-native` feature (the Keychain).
- Dismissed security alerts:
  - **glib** (GHSA-wrw7-89jp-8q8g, `VariantStrIter` unsoundness, fixed in glib 0.20), dismissed
    as "not used" (2026-10-13). glib 0.18 comes only from Tauri's Linux dependencies (gtk 0.18,
    webkit2gtk); `cargo tree -i glib --target x86_64-pc-windows-msvc` (and the two macOS
    targets) prints nothing, so no Windows or macOS build contains it. It can't be updated while
    Tauri uses the gtk3 bindings, which stopped at 0.18. **Before any Linux build** (for example
    Kinetra Node), check whether Tauri has moved to newer GTK bindings and whether the alert
    still applies; reopen it if it does.
  - **@sveltejs/kit** (GHSA-pfhg-q3qv-9q6r, open redirect via `use:enhance` form actions;
    GHSA-27mw-82g8-phjj, XSS via an untrusted `cache-control` from `setHeaders` on prerendered
    pages; Dependabot #6–#9, fixed only in SvelteKit 3.0), dismissed as "vulnerable code is not
    used" (2026-10-26). Kinetra is a static SPA (`adapter-static`, `ssr = false`): no
    `use:enhance` or `$app/forms`, no form actions or server routes (`+page.server`, `+server`),
    no `setHeaders`. **If any of those are added before the SvelteKit 3 upgrade** (in the
    backlog), reopen the alerts.
  - **@sveltejs/kit, remote functions** (GHSA-3r8g-jcqq-3p5j, high: a crafted request blocks the
    event loop while a remote `form` / `query` / `command` parses it; GHSA-6cf5-gc4q-fm3x,
    medium: private `query.batch` functions could share a batch; Dependabot #19–#22, fixed only in
    SvelteKit 3.1.1). Both need the experimental remote functions flag; Kinetra has no
    `*.remote.ts` files, no `$app/server` and no SvelteKit server at all (the app is static
    files in the WebView). **If remote functions are added before the SvelteKit 3 upgrade**,
    reopen them.
  - Fixed by updating (2026-12-06): @sveltejs/kit 2.70.4 (GHSA-rqp5-r3wg-vg35, cross-origin
    import on client navigation, only with `router.resolution: 'server'`, which Kinetra doesn't
    set) and @sveltejs/adapter-static 3.0.11 (GHSA-jf9x-2fg2-hx4w, prerendered paths read as
    regular expressions in a generated Vercel route config; Kinetra isn't built for Vercel).
- `cargo audit` ignores (`src-tauri/.cargo/audit.toml`):
  - None in `audit.toml` (2026-12-07). The zip 4.6.1 ignores (RUSTSEC-2026-0367, -0368, -0369,
    -0429, -0545, -0548; GHSA-m665-v7pm-7grj, GHSA-q7v9-x93c-xqv3, GHSA-8hxf-qr8p-62x4) went with
    tauri-plugin-updater 2.14.1, which requires zip 9 (zip 9.9.0 in `Cargo.lock`). zip was never
    compiled into a shipped build: the updater lists it as a Windows-only dependency behind its
    `zip` feature, which Kinetra enables on macOS only.
  - **deepmerge 4.3.1** (GHSA-gcqx-w48m-w2h4, prototype pollution, no fix; Dependabot #13,
    dismissed as "not used" 2026-10-30): only in the build tooling
    (`@sveltejs/vite-plugin-svelte`), merging our own config; never in the app.
- `pnpm-workspace.yaml` overrides `cookie` to 0.7 (GHSA-pxg6-pf52-xh8x) because SvelteKit 2
  still asks for ^0.6.0; drop the override once SvelteKit's own range allows 0.7.

## Icons

The app icon's master is `src-tauri/icons/kinetra-app-icon-1024.png`. After changing it:
`pnpm tauri icon src-tauri/icons/kinetra-app-icon-1024.png` (then delete the `android/` and `ios/`
folders it adds), then `pnpm run icon:canary`.
