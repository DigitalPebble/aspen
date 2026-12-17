// SPDX-License-Identifier: Apache-2.0

mod config;
mod estimator;
mod jobs;
mod locations;
mod model;
mod summary;

use anyhow::{bail, Context, Result};
use chrono::Datelike;
use clap::Parser;
use model::ActionsBill;
use std::fs::{self, OpenOptions};
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, clap::ValueEnum)]
enum Source {
    /// Organization billing API (needs organization Administration read)
    Billing,
    /// Jobs of the repository's workflow runs (needs only Actions read)
    Jobs,
}

/// Aspen - GitHub Actions Carbon Estimator
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Path to a local billing JSON file (instead of fetching from GitHub API)
    #[arg(short, long)]
    file: Option<String>,

    /// GitHub token, read only from the INPUT_GITHUB_TOKEN environment variable so that it
    /// never shows up in the process list or the shell history: `actions: read` on the
    /// repository for `jobs`, organization Administration (read) for `billing`
    #[arg(skip = std::env::var("INPUT_GITHUB_TOKEN").ok())]
    token: Option<String>,

    /// GitHub organization name
    #[arg(short, long, env = "INPUT_ORGANIZATION")]
    organization: Option<String>,

    /// GitHub user name, to fetch the billing data of a personal account instead of an organization
    #[arg(short, long, conflicts_with = "organization")]
    user: Option<String>,

    /// Restrict the report to a single repository ("owner/name"); the organization is derived from it
    #[arg(short, long, env = "INPUT_REPOSITORY")]
    repository: Option<String>,

    /// Where to get the usage data from: the organization billing API or the repository's workflow jobs
    #[arg(long, env = "INPUT_SOURCE", value_enum, default_value = "billing")]
    source: Source,

    /// Number of days of usage to analyse, up to today (billing source: ignored when --year, --month or --day is set)
    #[arg(long, env = "INPUT_DAYS", default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..))]
    days: u32,

    /// Read the cloud region each job ran in from its log, and use the carbon intensity, PUE
    /// and water factors of that region instead of US averages (jobs source, or a file of
    /// usage items that have a region; one more API request per Linux or Windows job)
    #[arg(long, env = "INPUT_LOCATIONS", value_parser = clap::builder::FalseyValueParser::new())]
    locations: bool,

    /// Year of the billing usage report (billing source only; replaces --days)
    #[arg(long, env = "INPUT_YEAR", value_parser = clap::value_parser!(u32).range(2000..=9999))]
    year: Option<u32>,

    /// Month (1-12) of the billing usage report (billing source only)
    #[arg(long, env = "INPUT_MONTH", value_parser = clap::value_parser!(u32).range(1..=12))]
    month: Option<u32>,

    /// Day (1-31) of the billing usage report (billing source only)
    #[arg(long, env = "INPUT_DAY", value_parser = clap::value_parser!(u32).range(1..=31))]
    day: Option<u32>,

    /// Path where the carbon estimate report will be saved
    #[arg(
        short = 'O',
        long,
        env = "INPUT_OUTPUT_PATH",
        default_value = "./carbon-estimate.json"
    )]
    output: String,

    /// Path where a shields.io endpoint badge (JSON) will be written
    #[arg(long, env = "INPUT_BADGE_PATH")]
    badge: Option<String>,

    /// File to append a markdown summary to (totals, per repository, per workflow with `jobs`, and per SKU)
    #[arg(short, long, env = "GITHUB_STEP_SUMMARY")]
    summary: Option<String>,

    /// File to append step outputs to (set automatically by GitHub Actions)
    #[arg(long, env = "GITHUB_OUTPUT", hide = true)]
    github_output: Option<String>,
}

fn append_to_file(path: &str, content: &str) -> Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("Failed to open {}", path))?;
    file.write_all(content.as_bytes())
        .with_context(|| format!("Failed to write to {}", path))
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Filter mode: billing JSON piped on stdin, with nothing saying where else to get
    // the data from. The token is not part of the check, since it lives in the
    // environment and is often exported in the shell.
    let unset = |v: &Option<String>| v.as_deref().is_none_or(str::is_empty);
    let filter_mode = cli.file.is_none()
        && unset(&cli.organization)
        && unset(&cli.user)
        && unset(&cli.repository)
        && !std::io::stdin().is_terminal();

    let repo = cli
        .repository
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(model::parse_repository)
        .transpose()?;

    // The data is billing data when it comes from the billing API (which needs a key
    // with organization access) or from a file. The badge is gold for billing data. For
    // the jobs source, which is less accurate, it is silver with --locations and bronze
    // without.
    let mut badge_source = summary::SOURCE_JOBS;
    let mut badge_period = String::new();

    let bill = if filter_mode {
        let mut input = String::new();
        std::io::stdin()
            .read_to_string(&mut input)
            .context("Failed to read from stdin")?;
        ActionsBill::from_json(&input)?
    } else if let Some(input_path) = &cli.file {
        println!("Loading billing data from file: {}", input_path);
        let bill = ActionsBill::from_file(Path::new(input_path))?;
        println!("Loaded {} usage items", bill.usage_items.len());
        badge_source = summary::SOURCE_BILLING;
        bill
    } else if matches!(cli.source, Source::Jobs) {
        if cli.year.is_some() || cli.month.is_some() || cli.day.is_some() {
            bail!("--year, --month and --day are only supported with --source billing; use --days with --source jobs");
        }
        let token = cli
            .token
            .as_deref()
            .filter(|s| !s.is_empty())
            .context("GitHub token is required (set INPUT_GITHUB_TOKEN)")?;
        let (owner, name) = repo
            .as_ref()
            .context("--repository is required with --source jobs")?;
        println!("Fetching workflow jobs for {}/{}", owner, name);
        let bill = fetch_jobs_usage(token, owner, name, cli.days, cli.locations)?;
        badge_period = format!("{}d", cli.days);
        println!("Loaded {} usage items", bill.usage_items.len());
        bill
    } else {
        if cli.locations {
            bail!("--locations needs the job logs, so it only works with --source jobs");
        }
        let token =
            cli.token.as_deref().filter(|s| !s.is_empty()).context(
                "GitHub token is required when not using --file (set INPUT_GITHUB_TOKEN)",
            )?;
        let account = match cli.user.as_deref().filter(|s| !s.is_empty()) {
            Some(user) => Account::User(user),
            None => Account::Organization(
                repo.as_ref()
                    .map(|(o, _)| o.as_str())
                    .or(cli.organization.as_deref().filter(|s| !s.is_empty()))
                    .context("Organization or user is required when not using --file (set --organization, --user or INPUT_ORGANIZATION)")?,
            ),
        };
        println!("Fetching billing data for {}", account);
        print_quota(&reqwest::blocking::Client::new(), token);
        let bill = if cli.year.is_none() && cli.month.is_none() && cli.day.is_none() {
            badge_period = format!("{}d", cli.days);
            fetch_billing_last_days(token, &account, cli.days)?
        } else {
            badge_period = match (cli.year, cli.month, cli.day) {
                (Some(y), Some(m), Some(d)) => format!("{y}-{m:02}-{d:02}"),
                (Some(y), Some(m), None) => format!("{y}-{m:02}"),
                (Some(y), None, None) => y.to_string(),
                _ => String::new(),
            };
            fetch_billing_usage(token, &account, cli.year, cli.month, cli.day)?
        };
        badge_source = summary::SOURCE_BILLING;
        println!("Loaded {} usage items", bill.usage_items.len());
        bill
    };

    let mut bill = bill;
    if let Some((owner, name)) = &repo {
        bill.retain_repository(owner, name);
        println!(
            "Kept {} usage items for {}/{}",
            bill.usage_items.len(),
            owner,
            name
        );
    }
    if !filter_mode {
        println!("Estimating carbon footprint...");
    }
    if cli.locations {
        estimator::calculate_carbon_impact_with_locations(&mut bill);
    } else {
        estimator::calculate_carbon_impact(&mut bill);
    }

    let json = bill.to_json()?;

    if let Some(path) = cli.summary.as_deref().filter(|s| !s.is_empty()) {
        append_to_file(path, &summary::to_markdown(&bill))?;
    }
    if let Some(path) = cli.github_output.as_deref().filter(|s| !s.is_empty()) {
        append_to_file(path, &summary::step_outputs(&bill))?;
    }

    if filter_mode {
        println!("{}", json);
    } else {
        if let Some(parent) = Path::new(&cli.output).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&cli.output, &json)?;
        println!("Carbon estimate saved to: {}", cli.output);
        if let Some(path) = cli.badge.as_deref().filter(|s| !s.is_empty()) {
            if let Some(parent) = Path::new(path).parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(
                path,
                summary::badge_json(&bill, &badge_period, badge_source, cli.locations),
            )?;
            println!("Badge saved to: {}", path);
        }
    }

    Ok(())
}

/// The account whose billing data is fetched.
enum Account<'a> {
    Organization(&'a str),
    User(&'a str),
}

impl Account<'_> {
    fn name(&self) -> &str {
        match self {
            Account::Organization(name) | Account::User(name) => name,
        }
    }

    fn usage_url(&self) -> String {
        match self {
            Account::Organization(name) => format!(
                "https://api.github.com/organizations/{}/settings/billing/usage",
                name
            ),
            Account::User(name) => {
                format!(
                    "https://api.github.com/users/{}/settings/billing/usage",
                    name
                )
            }
        }
    }
}

impl std::fmt::Display for Account<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Account::Organization(name) => write!(f, "organization: {}", name),
            Account::User(name) => write!(f, "user: {}", name),
        }
    }
}

/// Fetches the billing usage of the last `days` days, today included, to match the
/// period of the jobs source. A yearly report only has one item per month, so each
/// month overlapping the period is fetched on its own (daily items) and the items
/// before the first day are dropped.
fn fetch_billing_last_days(token: &str, account: &Account, days: u32) -> Result<ActionsBill> {
    let today = chrono::Utc::now().date_naive();
    let since = today - chrono::Duration::days(days as i64);
    let since_str = since.format("%Y-%m-%d").to_string();

    let mut bill = ActionsBill::default();
    let (mut year, mut month) = (since.year(), since.month());
    while (year, month) <= (today.year(), today.month()) {
        let monthly = fetch_billing_usage(token, account, Some(year as u32), Some(month), None)?;
        bill.usage_items.extend(
            monthly
                .usage_items
                .into_iter()
                .filter(|i| i.date.get(..10).is_some_and(|d| d >= since_str.as_str())),
        );
        (year, month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
    }
    Ok(bill)
}

fn fetch_billing_usage(
    token: &str,
    account: &Account,
    year: Option<u32>,
    month: Option<u32>,
    day: Option<u32>,
) -> Result<ActionsBill> {
    let mut url = account.usage_url();
    let params: Vec<String> = [("year", year), ("month", month), ("day", day)]
        .iter()
        .filter_map(|(k, v)| v.map(|v| format!("{}={}", k, v)))
        .collect();
    if !params.is_empty() {
        url = format!("{}?{}", url, params.join("&"));
    }

    let client = reqwest::blocking::Client::new();
    let request = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", format!("Aspen/{}", account.name()))
        .build()
        .context("Failed to build request")?;

    let headers = request.headers().clone();
    let response = client
        .execute(request)
        .context("Failed to send request to GitHub API")?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().unwrap_or_default();
        let curl = headers
            .iter()
            .fold(format!("curl -s \"{}\"", url), |acc, (k, v)| {
                format!("{} -H \"{}: {}\"", acc, k, v.to_str().unwrap_or("?"))
            });
        bail!(
            "Failed to fetch Actions billing: {} - {}\n{}",
            status.as_u16(),
            body,
            curl
        );
    }

    let body = response.text()?;
    ActionsBill::from_json(&body)
}

/// GitHub returns at most this many results for a filtered runs query, whatever the pagination.
const RUNS_QUERY_CAP: usize = 1000;
const RUN_PAGE_SIZE: usize = 100;
/// Most runs Aspen will list when the remaining API quota cannot be read: the highest hourly
/// limit any token gets (GitHub Enterprise Cloud). Otherwise the remaining quota is the cap,
/// as each run needs one more request to fetch its jobs.
const FALLBACK_MAX_RUNS: usize = 15000;

/// Error for a period whose runs cannot all be listed.
fn too_many_runs(detail: String) -> anyhow::Error {
    anyhow::anyhow!(
        "{}. No report generated, as the results would be incomplete. Reduce `days` (--days) \
         to cover fewer workflow runs.",
        detail
    )
}

/// The GitHub API rate limit was reached.
#[derive(Debug)]
struct RateLimited;

impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GitHub API rate limit reached")
    }
}

impl std::error::Error for RateLimited {}
/// Number of threads fetching the jobs of workflow runs concurrently.
const JOB_WORKERS: usize = 8;

/// Maximum number of attempts for one GitHub API request.
const MAX_ATTEMPTS: u32 = 5;

/// A failure worth retrying: a network error or a 5xx response.
#[derive(Debug)]
struct Transient(String);

impl std::fmt::Display for Transient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Transient {}

/// GETs a GitHub API URL, retrying network errors and 5xx responses with
/// exponential backoff (1s, 2s, 4s, 8s). Rate limits and other errors fail at once.
fn get_json(client: &reqwest::blocking::Client, token: &str, url: &str) -> Result<String> {
    get_json_with_backoff(client, token, url, std::time::Duration::from_secs(1))
}

fn get_json_with_backoff(
    client: &reqwest::blocking::Client,
    token: &str,
    url: &str,
    base_delay: std::time::Duration,
) -> Result<String> {
    with_retries(base_delay, || Ok(get_once(client, token, url)?.text()?))
}

/// Runs a request, retrying it while it fails with a `Transient` error, with exponential
/// backoff from `base_delay`, up to `MAX_ATTEMPTS` attempts.
fn with_retries<T>(
    base_delay: std::time::Duration,
    mut request: impl FnMut() -> Result<T>,
) -> Result<T> {
    let mut attempt = 1;
    loop {
        match request() {
            Err(e) if attempt < MAX_ATTEMPTS && e.downcast_ref::<Transient>().is_some() => {
                let delay = base_delay * (1 << (attempt - 1));
                eprintln!(
                    "Attempt {}/{} failed ({}), retrying in {:.1}s",
                    attempt,
                    MAX_ATTEMPTS,
                    e,
                    delay.as_secs_f32()
                );
                std::thread::sleep(delay);
                attempt += 1;
            }
            result => return result,
        }
    }
}

/// A GitHub API request that failed with a client error other than a rate limit.
#[derive(Debug)]
struct ApiError {
    status: u16,
    message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

/// Sends one GET request to the GitHub API and returns the response if it succeeded.
/// Network errors and 5xx responses fail with `Transient`, rate limits with `RateLimited`
/// and other errors with `ApiError`.
fn get_once(
    client: &reqwest::blocking::Client,
    token: &str,
    url: &str,
) -> Result<reqwest::blocking::Response> {
    let response = client
        .get(url)
        .header("Authorization", format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "Aspen")
        .send()
        .map_err(|e| Transient(format!("Failed to send request to {}: {}", url, e)))?;
    let status = response.status();
    let rate_limited = status.as_u16() == 429
        || (status.as_u16() == 403
            && response
                .headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                == Some("0"));
    if rate_limited {
        return Err(RateLimited.into());
    }
    if !status.is_success() {
        let message = format!(
            "GitHub API request {} failed: {} - {}",
            url,
            status.as_u16(),
            response.text().unwrap_or_default()
        );
        if status.is_server_error() {
            return Err(Transient(message).into());
        }
        return Err(ApiError {
            status: status.as_u16(),
            message,
        }
        .into());
    }
    Ok(response)
}

/// A completed workflow run, as listed by the runs API.
#[derive(serde::Deserialize)]
struct Run {
    id: u64,
    name: Option<String>,
    path: Option<String>,
    conclusion: Option<String>,
}

/// Conclusions of runs whose jobs never ran: `skipped` runs only hold zero-length skipped jobs
/// and `action_required` runs are waiting for approval and have no jobs. Fetching their jobs
/// would cost one API request each for no usage, so they are dropped when listed.
const IDLE_CONCLUSIONS: [&str; 2] = ["skipped", "action_required"];

impl Run {
    fn ran(&self) -> bool {
        !self
            .conclusion
            .as_deref()
            .is_some_and(|c| IDLE_CONCLUSIONS.contains(&c))
    }
}

/// Fetches the jobs of one workflow run and converts them to usage items.
fn fetch_run_items(
    client: &reqwest::blocking::Client,
    token: &str,
    base: &str,
    run: &Run,
    owner: &str,
    repo: &str,
) -> Result<Vec<model::UsageItem>> {
    // `path` can carry a ref suffix (`ci.yml@refs/heads/main`)
    let path = run
        .path
        .as_deref()
        .map(|p| p.split('@').next().unwrap_or(p).to_string());
    let name = run.name.clone().or_else(|| path.clone());
    let mut all = Vec::new();
    for jobs_page in 1.. {
        let url = format!(
            "{}/runs/{}/jobs?filter=all&per_page=100&page={}",
            base, run.id, jobs_page
        );
        let body = get_json(client, token, &url)?;
        let mut items = jobs::items_from_jobs(&body, owner, repo)?;
        for item in &mut items {
            item.workflow_name = name.clone();
            item.workflow_path = path.clone();
        }
        let total = serde_json::from_str::<serde_json::Value>(&body)?["jobs"]
            .as_array()
            .map_or(0, |a| a.len());
        all.extend(items);
        if total < 100 {
            break;
        }
    }
    Ok(all)
}

fn fetch_jobs_usage(
    token: &str,
    owner: &str,
    repo: &str,
    days: u32,
    locations: bool,
) -> Result<ActionsBill> {
    collect_jobs_usage(token, owner, repo, days, locations).map_err(|e| {
        if e.downcast_ref::<RateLimited>().is_some() {
            anyhow::anyhow!(
                "GitHub API rate limit reached while reading workflow runs, no report generated. \
                 The `jobs` source needs about one request per run, plus one per job with \
                 `locations`, and the built-in token allows 1,000 requests per hour (15,000 on \
                 GitHub Enterprise Cloud). Reduce `days`, turn off `locations`, use a \
                 personal access token (5,000 requests per hour) if this token only gets 1,000, \
                 or switch to the `billing` source, which needs far fewer requests."
            )
        } else {
            e
        }
    })
}

/// Lists the completed runs created between `start` and `end` (both inclusive, to the second),
/// leaving out the runs whose jobs never ran (see `IDLE_CONCLUSIONS`). GitHub caps a filtered
/// query at 1000 results, so a window holding more is halved and each half is listed on its own.
/// Fails as soon as more than `max_runs` runs are kept.
fn list_runs(
    client: &reqwest::blocking::Client,
    token: &str,
    base: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
    max_runs: usize,
    runs: &mut Vec<Run>,
) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Runs {
        #[serde(default)]
        total_count: usize,
        #[serde(default)]
        workflow_runs: Vec<Run>,
    }

    const FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";
    let start = chrono::DateTime::from_timestamp(start.timestamp(), 0).unwrap_or(start);
    let end = chrono::DateTime::from_timestamp(end.timestamp(), 0).unwrap_or(end);
    let splittable = end > start;

    let mut window: Vec<Run> = Vec::new();
    let mut listed_count = 0;
    let mut capped = false;
    for page in 1..=(RUNS_QUERY_CAP / RUN_PAGE_SIZE) as u32 {
        let url = format!(
            "{}/runs?status=completed&created={}..{}&per_page={}&page={}",
            base,
            start.format(FORMAT),
            end.format(FORMAT),
            RUN_PAGE_SIZE,
            page
        );
        let listed: Runs = serde_json::from_str(&get_json(client, token, &url)?)?;
        if page == 1 && listed.total_count > RUNS_QUERY_CAP {
            capped = true;
            break;
        }
        let count = listed.workflow_runs.len();
        listed_count += count;
        window.extend(listed.workflow_runs.into_iter().filter(Run::ran));
        eprintln!(
            "Listed {} workflow runs (page {}), {} with jobs to fetch so far",
            listed_count,
            page,
            runs.len() + window.len()
        );
        if runs.len() + window.len() > max_runs {
            return Err(too_many_runs(format!(
                "More than {} workflow runs with jobs to fetch, more than the API quota allows",
                max_runs
            )));
        }
        if count < RUN_PAGE_SIZE {
            break;
        }
    }
    capped |= listed_count >= RUNS_QUERY_CAP;

    if !capped {
        runs.extend(window);
        return Ok(());
    }
    if !splittable {
        return Err(too_many_runs(format!(
            "More than {} workflow runs were created at {}, the most GitHub returns for one query",
            RUNS_QUERY_CAP,
            start.format(FORMAT)
        )));
    }
    eprintln!(
        "More than {} workflow runs between {} and {}, splitting the period",
        RUNS_QUERY_CAP,
        start.format(FORMAT),
        end.format(FORMAT)
    );
    let mid = start + (end - start) / 2;
    list_runs(client, token, base, start, mid, max_runs, runs)?;
    list_runs(
        client,
        token,
        base,
        mid + chrono::Duration::seconds(1),
        end,
        max_runs,
        runs,
    )
}

struct Quota {
    limit: usize,
    remaining: usize,
    reset: String,
}

/// Reads the hourly limit and remaining core GitHub API quota from `/rate_limit` (which does not count against
/// the quota). Returns `None` if the endpoint cannot be read or parsed.
fn fetch_quota(client: &reqwest::blocking::Client, token: &str) -> Option<Quota> {
    #[derive(serde::Deserialize)]
    struct Core {
        limit: usize,
        remaining: usize,
        reset: i64,
    }
    #[derive(serde::Deserialize)]
    struct Resources {
        core: Core,
    }
    #[derive(serde::Deserialize)]
    struct RateLimit {
        resources: Resources,
    }

    let body = get_json(client, token, "https://api.github.com/rate_limit").ok()?;
    let limit = serde_json::from_str::<RateLimit>(&body).ok()?;
    let core = limit.resources.core;
    let reset = chrono::DateTime::from_timestamp(core.reset, 0)
        .map(|t| t.format("%H:%M UTC").to_string())
        .unwrap_or_else(|| "later".to_string());
    Some(Quota {
        limit: core.limit,
        remaining: core.remaining,
        reset,
    })
}

fn print_quota_line(quota: &Quota) {
    println!(
        "GitHub API quota: {} of {} requests per hour remaining (resets at {})",
        quota.remaining, quota.limit, quota.reset
    );
}

fn print_quota(client: &reqwest::blocking::Client, token: &str) {
    if let Some(quota) = fetch_quota(client, token) {
        print_quota_line(&quota);
    }
}

/// Fails before fetching when the remaining API quota cannot cover `needed` requests, one per
/// run or per job log as `what` says ("the jobs of 201 workflow runs"). The `/rate_limit`
/// endpoint does not count against the quota. If it cannot be read, the check is skipped and
/// the rate limit error handling applies as usual.
fn check_quota(
    client: &reqwest::blocking::Client,
    token: &str,
    needed: usize,
    what: &str,
) -> Result<()> {
    let Some(quota) = fetch_quota(client, token) else {
        return Ok(());
    };
    println!(
        "GitHub API quota: {} requests remaining (resets at {}), about {} needed to fetch {}",
        quota.remaining, quota.reset, needed, what
    );
    if quota.remaining >= needed {
        return Ok(());
    }
    bail!(
        "Fetching {} needs about {} API requests, but only {} remain until the quota resets at {}. \
         No report generated. Reduce `days` (--days), turn off `locations` (--locations) if it is on, \
         use a personal access token (5,000 requests per hour) if this token only gets 1,000, or \
         switch to the `billing` source, which needs far fewer requests.",
        what,
        needed,
        quota.remaining,
        quota.reset
    )
}

/// Runs `task` on each element of `inputs` with a pool of `JOB_WORKERS` threads and returns
/// the results in the order of the inputs. Stops at the first error and returns it.
/// `progress` prints how many are done, every twentieth of the way.
fn run_in_pool<T: Sync, R: Send>(
    inputs: &[T],
    task: impl Fn(&T) -> Result<R> + Sync,
    progress: impl Fn(usize, usize) + Sync,
) -> Result<Vec<R>> {
    let total = inputs.len();
    let workers = JOB_WORKERS.min(total.max(1));
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..total).map(|_| None).collect());
    let first_error: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    let step = (total / 20).max(1);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if failed.load(Ordering::Relaxed) {
                    return;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(input) = inputs.get(i) else { return };
                match task(input) {
                    Ok(result) => {
                        results.lock().unwrap()[i] = Some(result);
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if n.is_multiple_of(step) || n == total {
                            progress(n, total);
                        }
                    }
                    Err(e) => {
                        failed.store(true, Ordering::Relaxed);
                        first_error.lock().unwrap().get_or_insert(e);
                        return;
                    }
                }
            });
        }
    });

    if let Some(e) = first_error.into_inner().unwrap() {
        return Err(e);
    }
    Ok(results
        .into_inner()
        .unwrap()
        .into_iter()
        .flatten()
        .collect())
}

/// Reads where a job ran from the start of its log. Returns `None` when the log is gone
/// (GitHub deletes logs after the retention period, 90 days by default) or does not say.
fn fetch_job_location(
    client: &reqwest::blocking::Client,
    token: &str,
    base: &str,
    job_id: u64,
) -> Result<Option<locations::Location>> {
    // redirects to a short-lived blob storage URL; reqwest drops the token when following it
    let url = format!("{}/jobs/{}/logs", base, job_id);
    match with_retries(std::time::Duration::from_secs(1), || {
        get_once(client, token, &url)
    }) {
        Ok(response) => Ok(jobs::location_from_log(std::io::BufReader::new(response))),
        Err(e)
            if e.downcast_ref::<ApiError>()
                .is_some_and(|a| a.status == 404 || a.status == 410) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Sets the cloud and region of each item from the log of its job. Only the logs of the
/// runners that report a location are fetched (see `jobs::sku_has_location`).
fn fetch_locations(
    client: &reqwest::blocking::Client,
    token: &str,
    base: &str,
    bill: &mut ActionsBill,
) -> Result<()> {
    let targets: Vec<(usize, u64)> = bill
        .usage_items
        .iter()
        .enumerate()
        .filter(|(_, item)| jobs::sku_has_location(&item.sku))
        .filter_map(|(i, item)| item.job_id.map(|id| (i, id)))
        .collect();
    let what = format!("the logs of {} jobs", targets.len());
    check_quota(client, token, targets.len(), &what)?;
    eprintln!(
        "Reading the location of {} jobs from their logs",
        targets.len()
    );

    let found = run_in_pool(
        &targets,
        |(_, id)| fetch_job_location(client, token, base, *id),
        |n, total| eprintln!("Read the logs of {}/{} jobs", n, total),
    )?;

    let mut located = 0;
    for ((i, _), location) in targets.iter().zip(found) {
        if let Some(location) = location {
            let item = &mut bill.usage_items[*i];
            item.cloud = Some(location.cloud);
            item.region = Some(location.region);
            located += 1;
        }
    }
    println!(
        "Found the location of {} of {} jobs, the others use the default factors",
        located,
        bill.usage_items.len()
    );
    Ok(())
}

fn collect_jobs_usage(
    token: &str,
    owner: &str,
    repo: &str,
    days: u32,
    locations: bool,
) -> Result<ActionsBill> {
    let client = reqwest::blocking::Client::new();
    let max_runs = match fetch_quota(&client, token) {
        Some(quota) => {
            print_quota_line(&quota);
            quota.remaining
        }
        None => FALLBACK_MAX_RUNS,
    };
    let end = chrono::Utc::now();
    let start = end - chrono::Duration::days(days as i64);
    let base = format!("https://api.github.com/repos/{}/{}/actions", owner, repo);

    // List the runs first, splitting the period when it holds more than the API cap.
    let mut runs: Vec<Run> = Vec::new();
    list_runs(&client, token, &base, start, end, max_runs, &mut runs)?;
    let mut seen = std::collections::HashSet::new();
    runs.retain(|r| seen.insert(r.id));
    let what = format!("the jobs of {} workflow runs", runs.len());
    check_quota(&client, token, runs.len(), &what)?;

    // Then fetch the jobs of each run with a pool of worker threads.
    let total = runs.len();
    eprintln!(
        "Fetching jobs for {} runs with {} workers",
        total,
        JOB_WORKERS.min(total.max(1))
    );
    let results = run_in_pool(
        &runs,
        |run| fetch_run_items(&client, token, &base, run, owner, repo),
        |n, total| eprintln!("Fetched jobs for {}/{} runs", n, total),
    )?;
    let mut bill = ActionsBill::default();
    for items in results {
        bill.usage_items.extend(items);
    }
    if locations {
        fetch_locations(&client, token, &base, &mut bill)?;
    }
    Ok(bill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::time::Duration;

    /// Serves one canned HTTP response per connection, in order, and returns the base URL.
    /// The server thread ends once every response has been sent.
    fn serve(responses: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                // Read the request headers up to the blank line.
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                }
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        url
    }

    const BAD_GATEWAY: &str =
        "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const NOT_FOUND: &str =
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";

    fn get(url: &str) -> Result<String> {
        let client = reqwest::blocking::Client::new();
        get_json_with_backoff(&client, "token", url, Duration::from_millis(1))
    }

    #[test]
    fn retries_server_errors_then_succeeds() {
        let url = serve(vec![BAD_GATEWAY, BAD_GATEWAY, OK]);
        assert_eq!(get(&url).unwrap(), "{}");
    }

    #[test]
    fn gives_up_after_max_attempts() {
        let url = serve(vec![BAD_GATEWAY; MAX_ATTEMPTS as usize]);
        let err = get(&url).unwrap_err();
        assert!(err.to_string().contains("502"), "{}", err);
    }

    #[test]
    fn does_not_retry_client_errors() {
        // A second response is never served: a retry would hit a closed listener and
        // fail with a send error instead of the 404.
        let url = serve(vec![NOT_FOUND]);
        let err = get(&url).unwrap_err();
        assert!(err.to_string().contains("404"), "{}", err);
        assert!(err.downcast_ref::<Transient>().is_none());
    }

    #[test]
    fn runs_whose_jobs_never_ran_are_dropped() {
        let listed: Vec<Run> = serde_json::from_str(
            r#"[{"id":1,"conclusion":"success"},{"id":2,"conclusion":"skipped"},
                {"id":3,"conclusion":"action_required"},{"id":4,"conclusion":"cancelled"},
                {"id":5,"conclusion":null},{"id":6}]"#,
        )
        .unwrap();
        let kept: Vec<u64> = listed.into_iter().filter(Run::ran).map(|r| r.id).collect();
        assert_eq!(kept, vec![1, 4, 5, 6]);
    }
}
