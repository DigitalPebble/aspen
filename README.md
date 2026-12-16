<img src="resources/brand/seasons/aspen-icon-autumn.svg" width="96" alt="aspen">

# Aspen - GitHub Actions Carbon Estimator

[![CI Pipeline](https://raw.githubusercontent.com/bundesverband-green-software/landscape/refs/heads/main/badges/ci-pipeline.svg)](https://landscape.bundesverband-green-software.de)

[![CI CO2eq](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge.json)](https://github.com/DigitalPebble/aspen)
[![CI CO2eq billing](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge-billing.json)](https://github.com/DigitalPebble/aspen)
[![CI water](https://img.shields.io/badge/dynamic/json?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge.json&query=$.water_cooling_l&label=CI%20%F0%9F%92%A7&suffix=%20L&color=blue)](https://github.com/DigitalPebble/aspen)
[![CI energy](https://img.shields.io/badge/dynamic/json?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge.json&query=$.energy_wh&label=CI%20%E2%9A%A1&suffix=%20Wh&color=yellow)](https://github.com/DigitalPebble/aspen)

Aspen estimates the energy use, carbon emissions and water consumption of GitHub Actions for a repository, an organisation or a personal account. It reads either the jobs of your workflow runs or the GitHub billing report, applies a carbon estimation model (see [Methodology](#methodology)) and writes a JSON report, a markdown summary and an optional badge.

It runs in three ways:

1. [As a GitHub Action with the `jobs` source](#1-github-action-with-the-jobs-source): no secret needed, one repository.
2. [As a GitHub Action with the `billing` source](#2-github-action-with-the-billing-source): needs an organisation token, one repository.
3. [As a CLI outside GitHub Actions](#3-cli-outside-github-actions): a whole organisation or personal account.

Aspen estimates emissions from job durations and runner types; it does not measure energy on the runner. If you need measured, per-step energy figures, look at [eco-ci-energy-estimation](https://github.com/green-coding-solutions/eco-ci-energy-estimation/).

> 💡 **Did you know?** Aspens are among the largest living organisms on Earth. A famous quaking aspen grove in Utah called [Pando](https://en.wikipedia.org/wiki/Pando_(tree)) is a single clonal colony of about 47,000 stems. They all share one root system and are genetically identical. It is estimated to weigh around 6,000 tonnes, and parts of the root system may be thousands of years old.

## Why?

Data centres use a growing share of the world's electricity, and a large part of that capacity is in the US, where the grid still relies heavily on fossil fuels. CI runs on that infrastructure. The cost may not come from your wallet, especially if you use the free minutes, but it still falls on the planet. Knowing how much your workflows emit is the first step towards reducing it.

## Jobs vs billing: precision and coverage

| | `jobs` (default) | `billing` |
|---|---|---|
| Minutes | job duration rounded up to whole minutes | as billed |
| Runner type | inferred from the job labels | from the billing SKU |
| Self-hosted and larger runners | reported, but no estimate | as billed |
| Storage | not included | included |
| Per-workflow breakdown | yes, grouped by workflow file | no, the billing API does not expose workflows |
| Period | last `days` days (a rolling window ending now) | last `days` days, or any year, month or day via `--year`, `--month`, `--day` (CLI only) |
| Coverage | the repository the token belongs to | the whole organisation |
| Token | built-in `GITHUB_TOKEN` | organisation `Administration` (read) |
| API requests | one per workflow run that ran jobs, plus one per 100 runs listed | one per calendar month in the period |
| Speed | tens of seconds for a few hundred runs, limited by the token's hourly API quota: roughly 950 runs with the built-in token, 14,800 on GitHub Enterprise Cloud | one or two HTTP calls |
| Badge | ![CI CO2eq](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge.json) | ![CI CO2eq billing](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge-billing.json) |

`jobs` is an approximation: durations are rounded up and runner types are guessed from labels such as `ubuntu-latest` or `windows-latest`. `billing` is the data GitHub invoices, so it is the more precise of the two and the only one covering storage and the whole organisation, at the cost of a powerful token. Only `jobs` can tell you which workflow the emissions come from.

## 1. GitHub Action with the `jobs` source

Pin the action to a [release](https://github.com/DigitalPebble/aspen/releases) tag. The prebuilt binary is downloaded and its SHA-256 checksum verified, so there is no Rust toolchain and no build step. The archive's build attestation is also checked with `gh attestation verify`, and only attestations produced by this repository's `release.yml` workflow are accepted. When the action is pinned to a full commit SHA, which must be the commit a release tag points to, the attestation must also be for a binary built from exactly that commit (`--source-digest`), so the SHA pins the binary as well as the wrapper code.

When pinned to a commit SHA, the action downloads the release matching the version in its own `Cargo.toml`, so no extra input is needed:

```yaml
  - uses: DigitalPebble/aspen@<sha>
```

```yaml
permissions:
  actions: read

steps:
  - uses: DigitalPebble/aspen@v1
```

The action analyses the jobs of this repository's workflow runs with the built-in `GITHUB_TOKEN`. The token can only see this repository, and the data it reads is already visible to anyone who can see its Actions runs, so the risk is low.

The `jobs` source needs one API request per workflow run in the period, plus one per 100 runs listed. Runs whose conclusion is `skipped` or `action_required` (waiting for approval) never ran any job, so Aspen leaves them out and does not fetch their jobs. GitHub limits the built-in token to 1,000 requests per hour per repository, or 15,000 when the repository belongs to a GitHub Enterprise Cloud account, and all the workflows of the repository share that quota. With the built-in token, a report can therefore cover roughly 950 runs, or 14,800 on Enterprise Cloud. Aspen prints the remaining quota and the hourly limit when it starts, so the log shows which one applies.

Aspen never reports partial data. It prints an error and exits with a non-zero code, without writing the report or the summary, when:

- the period holds more runs than the requests left in the quota. Aspen reads the quota before listing the runs and stops listing as soon as there are more (it assumes 15,000 if it cannot read the quota), then checks again before fetching any job.
- the quota runs out during the fetch anyway. A run with more than 100 jobs needs extra requests, and other workflows may use the quota at the same time.
- more than 1,000 runs were created in the same second, which is the most GitHub returns for one query.

To fix it, lower `days`, pass a personal access token (5,000 requests per hour) as `github_token` if the built-in token only gets 1,000, or switch to the `billing` source, which needs one request per calendar month.

| Input | Default | Description |
|-------|---------|-------------|
| `source` | `jobs` | `jobs` or `billing` |
| `github_token` | `${{ github.token }}` | With `jobs`, `actions: read` is enough. With `billing`, an organisation token (see step 2) |
| `days` | `30` | Days of usage to analyse, up to today. The same period for both sources, so their figures are comparable |
| `output_path` | `carbon-estimate.json` | Where the report is saved |
| `badge_path` | `badge.json` | Where the badge JSON is written (empty to skip) |
| `publish_badge` | `false` | Commit the badge file to `badge_branch` of this repository (needs `contents: write`) |
| `badge_branch` | `badges` | Branch the badge is published to. Created if missing |
| `version` | the action's tag | Release to download, e.g. `v1.5.0`, `v1` (newest 1.x.y) or `latest`. When pinned to a SHA, the version in the action's `Cargo.toml` |

| Output | Description |
|--------|-------------|
| `report-path` | Path to the JSON report |
| `badge-path` | Path to the badge JSON |
| `total_co2eq_g` | Total estimated emissions (gCO2eq) |
| `total_energy_wh` | Total estimated energy usage (Wh) |
| `total_water_cooling_l` | Total estimated water consumed by data centre cooling (litres) |
| `total_water_electricity_l` | Total estimated water consumed to generate the electricity used (litres) |

The action also adds a markdown report (totals, per repository, per workflow and per runner SKU) to the job summary. The per-workflow table is only available with the `jobs` source: workflows are grouped by file, shown by name and linked to the file in the repository. Workflows sharing the same name in different files get separate rows.

The JSON report is written to the runner and discarded when the job ends. To keep it, give the Aspen step an `id` and upload the report as an artifact:

```yaml
steps:
  - uses: DigitalPebble/aspen@v1
    id: aspen
  - uses: actions/upload-artifact@v7
    with:
      name: carbon-estimate
      path: ${{ steps.aspen.outputs.report-path }}
```

### Add a badge

The action writes a [shields.io endpoint](https://shields.io/badges/endpoint-badge) file with the estimated emissions over the analysed period:

```json
{
  "aspen_version": "1.5.0",
  "co2eq_g": 25.295,
  "color": "c0c0c0",
  "energy_wh": 65.685,
  "label": "CI CO2eq (30d)",
  "message": "25.3 gCO2e",
  "minutes": 303,
  "period": "30d",
  "schemaVersion": 1,
  "source": "jobs",
  "water_cooling_l": 0.022,
  "water_electricity_l": 0.235
}
```

shields.io reads the first four keys and ignores the others. These hold the totals behind the badge and the version of Aspen that produced them.

The colour shows how the data was obtained: **silver** for the `jobs` source (inferred) and **gold** for the `billing` source (as billed).

To display it, let the action publish the file to a branch of your repository. Set `publish_badge: true` and give the job `contents: write`:

```yaml
permissions:
  actions: read
  contents: write

steps:
  - uses: DigitalPebble/aspen@v1
    with:
      publish_badge: true
```

The file is committed to the `badges` branch (created if it does not exist) as `badge.json`. Use `badge_branch` to pick another branch and `badge_path` to change the file name. Only the file name is kept on the branch, so `badge_path: out/badge-billing.json` is published as `badge-billing.json`. To publish both badges, run the action twice with different `badge_path` values.

Publishing always uses the built-in `GITHUB_TOKEN`, even with `source: billing`, so your organisation token never needs write access. The action works in a temporary directory and leaves your checkout untouched, so no `actions/checkout` step is required.

Then add this to your README, replacing `OWNER/REPO` with your repository (and `badges` / `badge.json` if you changed them):

```markdown
[![CI CO2eq](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/OWNER/REPO/badges/badge.json)](https://github.com/DigitalPebble/aspen)
```

To show another figure, use the shields.io [dynamic JSON badge](https://shields.io/badges/dynamic-json-badge) with a query on one of the totals. For example, the water used to cool the data centres:

```markdown
[![CI water](https://img.shields.io/badge/dynamic/json?url=https://raw.githubusercontent.com/OWNER/REPO/badges/badge.json&query=$.water_cooling_l&label=CI%20%F0%9F%92%A7&suffix=%20L&color=blue)](https://github.com/DigitalPebble/aspen)
```

Or the energy used, in watt-hours:

```markdown
[![CI energy](https://img.shields.io/badge/dynamic/json?url=https://raw.githubusercontent.com/OWNER/REPO/badges/badge.json&query=$.energy_wh&label=CI%20%E2%9A%A1&suffix=%20Wh&color=yellow)](https://github.com/DigitalPebble/aspen)
```

The labels use an emoji, URL-encoded: `%F0%9F%92%A7` is 💧 and `%E2%9A%A1` is ⚡. They are drawn with the font of the viewer's system, so they can look different from one device to another.

Each run that changes the totals adds a commit to the badge branch, so its history gives the footprint of the project over time. A new `aspen_version` can come with a change of methodology, so compare figures across versions with care.

The figures cover a rolling period, so a weekly schedule is usually enough. The badge only works for public repositories, as shields.io cannot read the badge branch of a private one. Keep this workflow restricted like any other with write access.

### Without a badge branch

Some projects cannot or do not want a `badges` branch, for example because of a branch policy. They can upload the badge as an artifact of the run instead, and let Aspen fetch it. The job then only needs `actions: read`, and nothing is written to your repository:

```yaml
permissions:
  actions: read

steps:
  - uses: DigitalPebble/aspen@v1
    id: aspen
  - uses: actions/upload-artifact@v7
    with:
      path: ${{ steps.aspen.outputs.badge-path }}
      archive: false
```

With `archive: false` the artifact is the unzipped `badge.json` and takes the name of the file. This needs `actions/upload-artifact@v7`. With an older version, the file is zipped and you add `file: badge.json` to your entry below.

Then open a pull request against the `badges` branch of this repository, adding an entry to [adopters-nobadge.yml](https://github.com/DigitalPebble/aspen/blob/badges/adopters-nobadge.yml) (the quickest way is to [edit the file on GitHub](https://github.com/DigitalPebble/aspen/edit/badges/adopters-nobadge.yml)):

```yaml
- repo: OWNER/REPO
  repository_id: 123456789
  workflow: carbon.yml
  branch: main
  artifact: badge.json
```

| Field | Meaning |
|---|---|
| `repo` | Your repository, as `owner/name` |
| `repository_id` | The numeric id of your repository, from `gh api repos/OWNER/REPO --jq .id`. It stops the badge from being published for a different repository if yours is renamed or deleted and the name is reused |
| `workflow` | File name of the workflow that runs Aspen |
| `branch` | The branch the runs must be triggered on, normally your default branch. Runs from other branches and from pull requests are ignored |
| `artifact` | Name of the artifact with the badge, `badge.json` unless you set `name` or `badge_path` otherwise |
| `file` | Optional. The file inside the artifact, when it is zipped. Defaults to `artifact` |
| `output` | Optional. Name of the published badge, `carbon.json` by default. Use `carbon-billing.json` if you also publish the billing badge |

The workflow [adopters-badges.yml](.github/workflows/adopters-badges.yml) runs every Monday at 18:00 UTC. For each entry it takes the latest successful run on `schedule` or `workflow_dispatch` of the given workflow and branch, downloads the artifact, checks its digest and the content of the badge, and publishes it to `badge/OWNER/REPO/carbon.json` on the `badges` branch. A run is processed only once, and entries that fail the checks are skipped. Schedule your own workflow before Monday 18:00 UTC, so that the badge is fresh when it is collected. Your repository must be public.

Your badge is then at:

```markdown
[![CI CO2eq](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge/OWNER/REPO/carbon.json)](https://github.com/DigitalPebble/aspen)
```

To be counted in the [adopters list](ADOPTERS.md), add your project there with this URL as the link, as described in [Add your project](#add-your-project-to-the-adopters-list).

## 2. GitHub Action with the `billing` source

Set `source: billing` and pass an organisation token:

```yaml
steps:
  - uses: DigitalPebble/aspen@v1
    with:
      source: billing
      github_token: ${{ secrets.ORG_BILLING_TOKEN }}
```

### Token requirements

Organisation permissions → `Administration` → Read-only. Create a fine-grained personal access token with only this permission. Its resource owner must be your organisation (not your personal account), the organisation may need to approve it, and the token's user must be an organisation owner.

### Security considerations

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

## 3. CLI outside GitHub Actions

The CLI is for administrators who want data for the **entire organisation**, and for users who want data for their **personal account**. Without `--repository` nothing is filtered, so keep the output private. For an organisation, it needs the same token as the `billing` source. For a personal account, see [Personal accounts](#personal-accounts).

### Install

Binaries exist for Linux (x86_64, aarch64), macOS (aarch64) and Windows (x86_64). Download the archive for your platform from the [latest release](https://github.com/DigitalPebble/aspen/releases/latest). Assets are named `aspen-<tag>-<target>.tar.gz` (`.zip` on Windows), each with a checksum file named `aspen-<tag>-<target>.sha256`. On Linux x86_64:

```bash
curl -LO https://github.com/DigitalPebble/aspen/releases/latest/download/aspen-v1.5.0-x86_64-unknown-linux-gnu.tar.gz
tar xzf aspen-v1.5.0-x86_64-unknown-linux-gnu.tar.gz
```

Put the `aspen` binary somewhere on your `PATH`. To build from source instead, install a [Rust toolchain](https://rustup.rs/) and run:

```bash
git clone https://github.com/DigitalPebble/aspen.git
cd aspen
cargo install --path .
```

### Usage

The token is read from the `INPUT_GITHUB_TOKEN` environment variable. There is no `--token` option on purpose: a value passed on the command line shows up in the process list, in your shell history and in the output of tools such as `cargo run`. To type or paste it without it being echoed or stored in your history:

```bash
read -rs INPUT_GITHUB_TOKEN && export INPUT_GITHUB_TOKEN
```

Or load it from a file only you can read (`chmod 600`), kept outside the repository:

```bash
export INPUT_GITHUB_TOKEN=$(< ~/.config/aspen/token)
```

Fetch the billing report of your organisation and enrich it:

```bash
aspen --organization your-org
```

By default this covers the last 30 days, like the `jobs` source; change it with `--days`. For a calendar period instead, use `--year`, `--month` and `--day`, e.g. `--year 2026 --month 10` for October.

The output is written to `./carbon-estimate.json`, or to the path given with `--output`. Both values can also come from environment variables (see the options below).

### Personal accounts

Repositories owned by your personal account have their own billing report, separate from any organisation. Fetch it with `--user` and your GitHub user name:

```bash
aspen --user your-name
```

`--user` cannot be combined with `--organization`. The period options (`--days`, `--year`, `--month` and `--day`) and `--repository` work as they do for an organisation. Usage billed to an organisation is not in this report.

The token is a fine-grained personal access token with Account permissions → `Plan` → Read-only. Create it on your personal account with only this permission. It can read the billing data of every repository your account owns, private ones included.

The items of a personal report have no `organizationName`, and Aspen leaves the field out of its output too. A saved report works with `--file` and on stdin. The token of the GH CLI usually lacks the `Plan` permission, so pass yours to it:

```bash
GH_TOKEN=$INPUT_GITHUB_TOKEN gh api /users/$USER_NAME/settings/billing/usage | aspen > carbon-estimate.json
```

### Other sources

To use the jobs of a single repository instead, with no administrator access:

```bash
aspen --source jobs --repository your-org/your-repo --days 30
```

To work from a saved billing file, using the [GH CLI](https://cli.github.com/):

```bash
gh api /organizations/$ORG/settings/billing/usage > gh_bill.json
aspen --file gh_bill.json --summary summary.md
```

With no arguments, Aspen reads a billing JSON from stdin and writes the result to stdout. Errors go to stderr.

```bash
gh api /organizations/$ORG/settings/billing/usage | aspen > carbon-estimate.json
```

```
Aspen - GitHub Actions Carbon Estimator

Usage: aspen [OPTIONS]

Options:
  -f, --file <FILE>                    Path to a local billing JSON file (instead of fetching from GitHub API)
  --source <SOURCE>                    Where to get the usage data from: `billing` (default) or `jobs` [env: INPUT_SOURCE=]
      --days <DAYS>                    Days of usage to analyse, up to today (billing source: ignored when --year, --month or --day is set) [env: INPUT_DAYS=] [default: 30]
      --year <YEAR>                    Year of the billing report (billing source only; replaces --days) [env: INPUT_YEAR=]
      --month <MONTH>                  Month (1-12) of the billing report (billing source only) [env: INPUT_MONTH=]
      --day <DAY>                      Day (1-31) of the billing report (billing source only) [env: INPUT_DAY=]
      --badge <BADGE>                  Path where a shields.io endpoint badge (JSON) will be written [env: INPUT_BADGE_PATH=]
  -r, --repository <REPOSITORY>        Restrict the report to a single repository ("owner/name"); the organization is derived from it [env: INPUT_REPOSITORY=]
  -o, --organization <ORGANIZATION>    GitHub organization name [env: INPUT_ORGANIZATION=]
  -u, --user <USER>                    GitHub user name, to fetch the billing data of a personal account instead of an organization
  -O, --output <OUTPUT>                Path where the carbon estimate report will be saved [env: INPUT_OUTPUT_PATH=] [default: ./carbon-estimate.json]
  -s, --summary <SUMMARY>              File to append a markdown summary to (totals, per repository, per workflow with `jobs`, and per SKU) [env: GITHUB_STEP_SUMMARY=]
  -h, --help                           Print help
  -V, --version                        Print version
```

## Output

Aspen adds two fields to each of the _usageItems_ of the usage report, `energy_usage_wh` and `co2eq_g`:

```json
{
  "date": "2026-02-01T04:48:44Z",
  "product": "actions",
  "sku": "Actions Linux",
  "quantity": 91,
  "unitType": "Minutes",
  "pricePerUnit": 0.006,
  "grossAmount": 0.546,
  "discountAmount": 0.546,
  "netAmount": 0,
  "organizationName": "DigitalPebble",
  "repositoryName": "spruce",
  "energy_usage_wh": 7.592,
  "co2eq_g": 2.672
}
```

With the `jobs` source, each item also carries `workflow_name` and `workflow_path` (e.g. `.github/workflows/ci.yml`). These keys are absent from `billing` reports.

## What next?

Once you have a first report, a few changes can bring the numbers down.

1. Use your own runners in a region with a low carbon intensity, such as Sweden or France. GitHub hosted runners are mostly in the US, so the same job usually emits less on a grid with more nuclear, hydro or wind.
2. Avoid triggering workflows when they are not needed. A change to the documentation should not lead to the code being built and tested again. Use `paths` or `paths-ignore` filters on your `push` and `pull_request` triggers, and add a `concurrency` group with `cancel-in-progress` so superseded runs stop early.
3. Run jobs on ARM runners where your code supports it, for example `ubuntu-24.04-arm`. In Aspen's model a 4 vCPU ARM Ubuntu runner draws 6.66 W against 11.52 W for the x86 one, a little over half. These figures come from instance types of other cloud providers (Scaleway for ARM, Azure for x86) and not from GitHub's own hardware, so treat the saving as an estimate. It also assumes the job takes about as long on both architectures, so compare durations after switching.
4. Cache dependencies and build outputs, so jobs spend less time downloading and compiling the same things.
5. Pick the smallest runner that does the job, and stop long jobs as soon as they fail.

## Adopters

Projects that run Aspen on a public repository are listed in [ADOPTERS.md](ADOPTERS.md).

[![Aspen adopters](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/adopters.json)](ADOPTERS.md)

The badge shows the number of listed projects and their combined emissions over 30 days. Each badge is scaled to a daily rate from its `period` and multiplied by 30. Badges without `co2eq_g` (older Aspen versions) are counted as adopters but add nothing to the emissions. The workflow [adopters.yml](.github/workflows/adopters.yml) refreshes it weekly and whenever the list changes.

### Add your project to the adopters list

Once your workflow publishes a badge, open a pull request that adds one line to [ADOPTERS.md](ADOPTERS.md):

```markdown
- [Project name](https://github.com/OWNER/REPO/blob/badges/badge.json)
```

Replace `OWNER/REPO` with your repository, keep the list in alphabetical order, and use `badge-billing.json` if you publish the billing badge. If your badge is collected by Aspen instead of living on a branch of your repository (see [Without a badge branch](#without-a-badge-branch)), use `https://github.com/DigitalPebble/aspen/blob/badges/badge/OWNER/REPO/carbon.json` as the link. The quickest way is to [edit the file on GitHub](https://github.com/DigitalPebble/aspen/edit/main/ADOPTERS.md), which forks the repository and opens the pull request for you. Then pick the `adopter.md` template from the template list on the pull request page, or paste its [checklist](.github/PULL_REQUEST_TEMPLATE/adopter.md) in the description.

## Methodology

Energy consumption estimates come from [BoaviztAPI](https://github.com/Boavizta/boaviztapi). The carbon intensity is an average for the US in 2025 from [Ember](https://ember-energy.org). The PUE is as reported by [Microsoft](https://datacenters.microsoft.com/sustainability/efficiency/) for its datacentres in America in 2025.

Storage billed in `GigabyteHours` uses the energy factor of the medium its SKU is assumed to use, times the number of copies kept of the data: SSD at 1.2 Wh per terabyte hour and a single copy for `Actions storage`, HDD at 0.65 Wh per terabyte hour and three copies for `Packages storage`. The factors come from the [SPRUCE storage module](https://opensourcegreenops.cloud/modules/#storage), and the same PUE and carbon intensity apply. Any other SKU billed in gigabyte hours is ignored, as are these two in any other unit.

See [METHODOLOGY.md](METHODOLOGY.md) for the full details: the formula, where the figures are configured, the assumptions behind them, what is not estimated and the known limitations.

## Contributing

We welcome contributions to the project, see [CONTRIBUTING.md](CONTRIBUTING.md) for instructions on how to do so. Contributions are not only about code: by testing Aspen on your repositories, talking about it or asking questions, you will be contributing too!

## Licence

Apache License 2.0

## Credits

Developed by [DigitalPebble](https://digitalpebble.com/).
Please get in touch if you need our help with GreenOps or digital sustainability in general.
You can also sponsor this project, which is always appreciated.

