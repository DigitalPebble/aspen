# Security

## Reporting a security concern

If you find a vulnerability in Aspen or have a security concern, please email [aspen@digitalpebble.com](mailto:aspen@digitalpebble.com) rather than opening a public issue.

## How the action verifies its binary

The action downloads a prebuilt binary from the [release](https://github.com/DigitalPebble/aspen/releases) matching its tag and verifies its SHA-256 checksum, so there is no Rust toolchain and no build step. The archive's build attestation is also checked with `gh attestation verify`, and only attestations produced by this repository's `release.yml` workflow are accepted.

When the action is pinned to a full commit SHA, which must be the commit a release tag points to, the attestation must also be for a binary built from exactly that commit (`--source-digest`), so the SHA pins the binary as well as the wrapper code. The action then downloads the release matching the version in its own `Cargo.toml`, so no extra input is needed:

```yaml
  - uses: DigitalPebble/aspen@<sha>
```

## The `jobs` source

The action reads the jobs of the repository's workflow runs with the built-in `GITHUB_TOKEN`. The token can only see this repository, and the data it reads is already visible to anyone who can see its Actions runs, so the risk is low.

## The `billing` source

**Read this before using `billing`, especially in a public repository.**

GitHub only exposes billing data at organisation level, so this token can read billing data for **every repository in your organisation, including private ones**. Aspen mitigates this but cannot remove it:

- Rows for all other repositories are discarded before anything is written to the report, the job summary or the step outputs.
- The filtering happens in Aspen **after** the API call. The token itself is not restricted to one repository.
- Anyone who can modify the workflow or the action reference can run other code with access to the secret and read the whole organisation's billing data. Treat the token as an organisation-wide credential.

Recommendations:

- Pin the action to a release tag or commit SHA, never a branch.
- Store the token in an environment secret limited to protected branches, with required reviewers, rather than a plain repository secret.
- Do not expose the secret to workflows triggered by pull requests from forks, and never use `pull_request_target` with it.
- Restrict who can push to or modify workflows (branch protection, CODEOWNERS on `.github/workflows`).
- Use a dedicated fine-grained token with only `Administration` (read), and rotate it regularly.
- In a public repository where you cannot guarantee the above, use the `jobs` source, run from a private repository, or use the CLI locally.
- The report, job summary and artifacts of a public repository are public. Only the selected repository's data is written to them.

Publishing a badge always uses the built-in `GITHUB_TOKEN`, even with `source: billing`, so your organisation token never needs write access.

## Tokens on the command line

The CLI reads the token from the `INPUT_GITHUB_TOKEN` environment variable. There is no `--token` option on purpose: a value passed on the command line shows up in the process list, in your shell history and in the output of tools such as `cargo run`. See [CLI.md](CLI.md#setting-the-token) for safe ways to set it.
