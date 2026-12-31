# Checking a change

Run `cargo +stable fmt --all -- --check` for quick feedback before opening a PR.
For local Windows verification run `cargo +stable test --locked` in the same
checkout between edits so Cargo can reuse compiled dependencies. CI runs both
checks in parallel when you open or update a PR. No separate verification
branch or installer build is needed for routine changes.

Only changes confined to docs/ and the two root READMEs skip CI. PRIVACY.md
is part of the executable. New pushes to a PR cancel its obsolete runs.
Successful Windows tests on main populate the dependency cache used by PRs.
The first run and changes to Rust or dependencies may require a cold build.

To measure a change, compare Windows test time, cache restore time and total
elapsed time from workflow creation to the last job finishing. Check for a
cache hit in the rust-cache step before comparing warm runs. Release packaging
still follows the README.
