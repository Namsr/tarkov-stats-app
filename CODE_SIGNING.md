# Code signing policy

**Status — preparation only.** v0.6.0 is unsigned. No certificate, approval,
sponsorship or endorsement is claimed. Project owner and proposed committer,
reviewer and signing approver — [Namsr](https://github.com/Namsr).
Outside contributions require review. The approver must inspect the exact
commit, workflow and build artifacts before approving each request.
All team members must use MFA on GitHub and SignPath.

[Privacy policy](docs/privacy.en.txt) · [Конфиденциальность](docs/privacy.ru.txt)
· [Components](docs/THIRD-PARTY.md)

The planned credit, applicable only after onboarding and signing, is
“Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org/)”.

## Release checklist

1. Confirm rights for all distributed sources, artwork, catalogs, installer
   and documentation. Review old tags, release assets and history before
   making the repository public. Excluding files from a build does not
   remove them from Git. Keep the repository private pending a separate decision.
2. Review the [terms](https://signpath.org/terms.html) and the privacy notice,
   provide a privacy contact, publish an eligible source and unsigned release
   only with owner approval, then [apply](https://signpath.org/apply).
   Document the available release, contributors and evidence of real use.
   Link this **Code signing policy** from every future download and release page.
3. After acceptance, confirm roles and credit. Limit the SignPath GitHub App
   to this repository. Require protected main, reviewed changes including
   workflows, GitHub-hosted builders, verified provenance and manual SignPath
   approval. Keep the signing credential out of builds from untrusted refs.
4. Configure two ZIP artifact definitions using sample unsigned workflow
   artifacts. Require exactly one expected PE in each, tarkov-stats-app.exe
   or TarkovStatsSetup.exe. Validate ProductName Tarkov Stats and the same
   ProductVersion as Cargo.toml, require Authenticode and timestamping.
   Confirm how the foundation wants the generated Inno uninstaller handled.
   This workflow covers the app and outer Setup only.
5. Set repository variables SIGNPATH_ORGANIZATION_ID, SIGNPATH_PROJECT,
   SIGNPATH_POLICY, SIGNPATH_APP_CONFIG, SIGNPATH_SETUP_CONFIG and
   SIGNPATH_CERT_SHA256 (approved leaf certificate SHA-256, 64 hex digits).
   Store SIGNPATH_API_TOKEN only as an Actions secret with submitter access.
   Set SIGNPATH_ENABLED to true last. Update the certificate pin after
   independent verification on renewal. Keep signing disabled before onboarding.
6. Run Windows build manually on main with sign selected. Inspect both
   requests separately. The verified signed application goes into Setup
   before Setup is submitted. Verify the downloaded binaries on a clean Windows
   machine. Publish only the approved final candidate with SHA256SUMS.
   A failed request never promotes an unsigned artifact. No job publishes,
   changes visibility or deploys a server.

See [GitHub integration](https://docs.signpath.io/trusted-build-systems/github).
