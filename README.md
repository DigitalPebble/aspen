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

## Why?

Data centres use a growing share of the world's electricity, and a large part of that capacity is in the US, where the grid still relies heavily on fossil fuels. CI runs on that infrastructure. The cost may not come from your wallet, especially if you use the free minutes, but it still falls on the planet. Knowing how much your workflows emit is the first step towards reducing it.

## Quick start

Add this job to a workflow of your repository:

```yaml
permissions:
  actions: read

steps:
  - uses: DigitalPebble/aspen@v1
```

The estimate for the last 30 days appears in the job summary. The sections below cover the options, the badge and the other ways to run Aspen.

## Jobs vs billing: precision and coverage

| | `jobs` (default) | `billing` |
|---|---|---|
| Minutes | job duration rounded up to whole minutes | as billed |
| Runner type | inferred from the job labels | from the billing SKU |
| Self-hosted and larger runners | reported, but no estimate | as billed |
| Storage | not included | included |
| Location | region of each Linux and Windows job with `locations`, US average otherwise | US average |
| Per-workflow breakdown | yes, grouped by workflow file | no, the billing API does not expose workflows |
| Period | last `days` days | last `days` days, or a calendar period with the CLI |
| Coverage | the repository the token belongs to | the whole organisation |
| Token | built-in `GITHUB_TOKEN` | organisation `Administration` (read) |
| Badge | ![CI CO2eq](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge.json) | ![CI CO2eq billing](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/DigitalPebble/aspen/badges/badge-billing.json) |

`jobs` is an approximation: durations are rounded up and runner types are guessed from labels such as `ubuntu-latest` or `windows-latest`. `billing` is the data GitHub invoices, so it is the more precise of the two and the only one covering storage and the whole organisation, at the cost of a powerful token. Only `jobs` can tell you which workflow the emissions come from.

## 1. GitHub Action with the `jobs` source

Pin the action to a [release](https://github.com/DigitalPebble/aspen/releases) tag or to the commit SHA of one. It downloads a prebuilt binary and verifies it, so there is no build step. [SECURITY.md](SECURITY.md#how-the-action-verifies-its-binary) explains the checks.

```yaml
permissions:
  actions: read

steps:
  - uses: DigitalPebble/aspen@v1
```

The action analyses the jobs of this repository's workflow runs with the built-in `GITHUB_TOKEN`, which can only see this repository.

It needs one API request per workflow run, and GitHub limits how many requests the token can make per hour. A report can cover about 950 runs, or 14,800 on GitHub Enterprise Cloud. If the period holds more, Aspen stops with an error instead of reporting partial data. Lower `days`, pass a personal access token as `github_token`, or switch to the `billing` source.

With `locations: true`, Aspen also reads the log of each Linux and Windows job to find the cloud region it ran in, and uses the carbon intensity, PUE and water factors of that region. This needs one more API request per job: a run with three Linux jobs costs four requests instead of one, so a report covers fewer runs. Logs are deleted after the repository's retention period (90 days by default), and macOS logs do not name a region, so those jobs keep the US averages. See [METHODOLOGY.md](METHODOLOGY.md#location-of-a-job).

| Input | Default | Description |
|-------|---------|-------------|
| `source` | `jobs` | `jobs` or `billing` |
| `github_token` | `${{ github.token }}` | With `jobs`, `actions: read` is enough. With `billing`, an organisation token (see step 2) |
| `days` | `30` | Days of usage to analyse, up to today. The same period for both sources, so their figures are comparable |
| `locations` | `false` | With `jobs`, use the factors of the region each job ran in (one more API request per job) |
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
  "color": "cd7f32",
  "energy_wh": 65.685,
  "label": "CI CO2eq (30d)",
  "locations": false,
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

The colour shows how the data was obtained: **bronze** for the `jobs` source (inferred, US averages), **silver** for the `jobs` source with `locations` (inferred, region of each job) and **gold** for the `billing` source (as billed). The `locations` key says whether the region of each job was used.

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

GitHub only exposes billing data at organisation level, so this token can read billing data for **every repository in your organisation, including private ones**. Aspen keeps only the current repository's rows in its output, but anyone who can change the workflow can use the token to read everything. **Read [SECURITY.md](SECURITY.md#the-billing-source) before using `billing`, especially in a public repository.**

## 3. CLI outside GitHub Actions

The CLI is for administrators who want data for the **entire organisation**, and for users who want data for their **personal account**. Without `--repository` nothing is filtered, so keep the output private. For an organisation, it needs the same token as the `billing` source.

### Install

Binaries exist for Linux (x86_64, aarch64), macOS (aarch64) and Windows (x86_64). Download the archive for your platform from the [latest release](https://github.com/DigitalPebble/aspen/releases/latest). On Linux x86_64:

```bash
curl -LO https://github.com/DigitalPebble/aspen/releases/latest/download/aspen-v1.5.0-x86_64-unknown-linux-gnu.tar.gz
tar xzf aspen-v1.5.0-x86_64-unknown-linux-gnu.tar.gz
```

Put the `aspen` binary somewhere on your `PATH`.

### Usage

Set the token in the `INPUT_GITHUB_TOKEN` environment variable ([CLI.md](CLI.md#setting-the-token) shows how to do it safely), then fetch the billing report of your organisation:

```bash
aspen --organization your-org
```

By default this covers the last 30 days; change it with `--days`. For a calendar period instead, use `--year`, `--month` and `--day`, e.g. `--year 2026 --month 10` for October. The output is written to `./carbon-estimate.json`, or to the path given with `--output`.

For the repositories of your personal account, use `--user your-name` with a token that has the `Plan` permission (see [Personal accounts](CLI.md#personal-accounts)).

To use the jobs of a single repository instead, with no administrator access:

```bash
aspen --source jobs --repository your-org/your-repo --days 30
```

[CLI.md](CLI.md) covers saved billing files, stdin and the full list of options, which `aspen --help` also prints.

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
3. Run jobs on ARM runners where your code supports it, for example `ubuntu-24.04-arm`. In Aspen's model an ARM runner uses a little over half the energy of an x86 one (see [METHODOLOGY.md](METHODOLOGY.md) for the figures and where they come from). It also assumes the job takes about as long on both architectures, so compare durations after switching.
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

See [METHODOLOGY.md](METHODOLOGY.md) for the full details: the formula, where the figures are configured, the assumptions behind them, what is not estimated and the known limitations.

## Contributing

We welcome contributions to the project, see [CONTRIBUTING.md](CONTRIBUTING.md) for instructions on how to do so. Contributions are not only about code: by testing Aspen on your repositories, talking about it or asking questions, you will be contributing too!

> 💡 **Did you know?** Aspens are among the largest living organisms on Earth. A famous quaking aspen grove in Utah called [Pando](https://en.wikipedia.org/wiki/Pando_(tree)) is a single clonal colony of about 47,000 stems. They all share one root system and are genetically identical. It is estimated to weigh around 6,000 tonnes, and parts of the root system may be thousands of years old.

## Licence

Apache License 2.0

## Credits

Developed by [DigitalPebble](https://digitalpebble.com/).
Please get in touch if you need our help with GreenOps or digital sustainability in general.
You can also sponsor this project, which is always appreciated.

