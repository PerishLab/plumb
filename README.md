# Plumb

Plumb checks the repository declaration, verifies the staged tree with Guard,
and stamps immutable release markers.

## Simplex workspaces

Declare external specification snapshots in `[release.specs]` and active
in-flight Issue generations in `[release.specs.issues]` in `plumb.toml`.
`plumb specs pull` verifies and caches the declared baseline, overlays, and
in-flight Issue generations in numeric ascending order, refusing cross-issue
same-path conflicts. Guard reuses a complete verified cache offline and stages
the specs for Simplex. Use `plumb specs pull --refresh` to observe newer
overlays or a newer floating baseline.

Check the consumers of a proposed Lemma version by supplying their repositories.

```sh
plumb follow ./consumer --verify perish/example/0.1.3/stable \
  --consumer ./another-consumer --json
```

The command reads each supplied repository's staged Simplex manifests and checks
affected Lemmas in dependency order, up to three hops. Compatible requirements
resolve to the highest requested patch. The report identifies each consumer by
its exact coordinate and stops at the first failed verification.

## Release preflight

Inspect the previous stable marker, minimum allowed next SemVer marker, seal
evolution, and any specification fold floor in temporary storage without writing
tags, refs, or working-tree files:

```sh
plumb release preflight --json
```

Pass `--target <MARKER>` to validate a proposed release marker before folding
specifications or opening a release branch.

## Managed Depot skills

Install, upgrade, inspect, stage, list, or uninstall marker-bound Wharf Depot
skill briefs across discovered agent seats. `--product` defaults to `plumb` and
keeps foreign product ledgers isolated under `<PLUMB_HOME>/state/skills/<product>.json`:

```sh
plumb skill install --product simplex
plumb skill --product simplex status --json
```

## CI cache transport

Declare, restore, and save compilation and verified read-only specification
material across clean-room organization Guard runs:

```sh
plumb cache transport --json --declare .
plumb cache transport --json --restore --fetch .
plumb cache transport --json --save .
```

When read-only Actions credentials are present, `--restore --fetch` also stages
the newest accepted default-branch `guard-runtime` baseline so full remote Guard
can reuse unchanged non-wildcard actions without trusting local commit proofs.
Baseline lookup admits only workflow runs whose head tree already appears in
fetched default-branch history, verifies either a direct head match or a
two-parent GitHub `pull_request` merge commit with identical tree and
`[base, head]` ancestry, and stops scanning after three rejected artifact
candidates.
