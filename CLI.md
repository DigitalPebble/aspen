# Aspen command line

The CLI is for administrators who want data for the **entire organisation**, and for users who want data for their **personal account**. Without `--repository` nothing is filtered, so keep the output private. The [README](README.md#3-cli-outside-github-actions) covers installing it and the common commands. This page has the rest.

## Build from source

Install a [Rust toolchain](https://rustup.rs/) and run:

```bash
git clone https://github.com/DigitalPebble/aspen.git
cd aspen
cargo install --path .
```

## Setting the token

The token is read from the `INPUT_GITHUB_TOKEN` environment variable. There is no `--token` option on purpose: a value passed on the command line shows up in the process list, in your shell history and in the output of tools such as `cargo run`. To type or paste it without it being echoed or stored in your history:

```bash
read -rs INPUT_GITHUB_TOKEN && export INPUT_GITHUB_TOKEN
```

Or load it from a file only you can read (`chmod 600`), kept outside the repository:

```bash
export INPUT_GITHUB_TOKEN=$(< ~/.config/aspen/token)
```

## Personal accounts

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

## Saved billing files

To work from a saved billing file, using the [GH CLI](https://cli.github.com/):

```bash
gh api /organizations/$ORG/settings/billing/usage > gh_bill.json
aspen --file gh_bill.json --summary summary.md
```

With no arguments, Aspen reads a billing JSON from stdin and writes the result to stdout. Errors go to stderr.

```bash
gh api /organizations/$ORG/settings/billing/usage | aspen > carbon-estimate.json
```

## Options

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
