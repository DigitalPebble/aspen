// SPDX-License-Identifier: Apache-2.0

//! Factors that depend on where a job ran: grid carbon intensity, PUE, WUE and WCF,
//! by cloud provider, region and year. The figures come from the resource files of
//! SPRUCE (<https://github.com/DigitalPebble/spruce>), copied unchanged into
//! `resources/spruce` by `scripts/update-spruce-data.sh`.
//!
//! The lookups follow SPRUCE: the figure for the year of the usage, else the closest
//! earlier year, else the first year published. A factor with no figure for a location
//! is `None`, and the caller falls back to the default in `config.json`.

use once_cell::sync::Lazy;
use regex_lite::Regex;
use std::collections::{BTreeMap, HashMap};

static EMBER_CSV: &str = include_str!("../resources/spruce/ember/ember_co2_intensity.csv");
static AZURE_PUE_WUE_CSV: &str = include_str!("../resources/spruce/azure-pue-wue.csv");
static AWS_PUE_WUE_CSV: &str = include_str!("../resources/spruce/aws-pue-wue.csv");
static WCF_CSV: &str = include_str!("../resources/spruce/wcf.csv");

static INSTANCE: Lazy<LocationFactors> = Lazy::new(LocationFactors::load);

/// Where a job ran, as given in its log: a cloud provider (`azure`, `aws`) and one of its
/// regions (`northcentralus`, `us-east-1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub cloud: String,
    pub region: String,
}

impl Location {
    /// Builds a location from the values of the `Cloud:` and `Region:` lines of a job log,
    /// with the provider in lower case to match the SPRUCE files.
    pub fn new(cloud: &str, region: &str) -> Self {
        Location {
            cloud: cloud.trim().to_lowercase(),
            region: region.trim().to_string(),
        }
    }
}

/// Figures by year. Year 0 holds a figure that is not broken down by year.
type ByYear = BTreeMap<i32, f64>;

/// Returns the figure for that year, else the closest earlier year, else the first one.
fn for_year(by_year: &ByYear, year: i32) -> Option<f64> {
    by_year
        .range(..=year)
        .next_back()
        .or_else(|| by_year.iter().next())
        .map(|(_, v)| *v)
}

/// PUE and WUE for one key of a provider's file: a region id, or a pattern over region ids.
#[derive(Default)]
struct PueWue {
    pue: ByYear,
    wue: ByYear,
}

/// The PUE and WUE published by one provider, looked up as SPRUCE does: the exact region,
/// then each pattern matching the region in the order of the file, then the `GLOBAL` row.
/// A tier without a figure for the factor is skipped.
#[derive(Default)]
struct ProviderPueWue {
    exact: HashMap<String, PueWue>,
    /// In the order of the file
    patterns: Vec<Pattern>,
    global: Option<PueWue>,
}

/// A geography-level row of a provider's file, whose RegionID is a pattern such as `af-.+`.
struct Pattern {
    /// The pattern as written in the file
    key: String,
    regex: Regex,
    factors: PueWue,
}

impl ProviderPueWue {
    fn parse(csv: &str) -> Self {
        let mut provider = ProviderPueWue::default();
        for fields in rows(csv) {
            // Name, RegionID, Year, PUE, WUE (WUE may be left out)
            if fields.len() < 4 {
                continue;
            }
            let key = fields[1];
            let year = if fields[2].is_empty() {
                0
            } else {
                match fields[2].parse() {
                    Ok(y) => y,
                    Err(_) => continue,
                }
            };
            let entry = provider.entry(key);
            if let Ok(pue) = fields[3].parse() {
                entry.pue.insert(year, pue);
            }
            if let Some(Ok(wue)) = fields.get(4).map(|v| v.parse()) {
                entry.wue.insert(year, wue);
            }
        }
        provider
    }

    fn entry(&mut self, key: &str) -> &mut PueWue {
        if key == "GLOBAL" {
            return self.global.get_or_insert_with(PueWue::default);
        }
        // only keys with regex metacharacters are patterns, as in SPRUCE
        if key.contains(['.', '+', '*']) {
            let i = match self.patterns.iter().position(|p| p.key == key) {
                Some(i) => i,
                None => {
                    // anchored, as Java's Matcher.matches() requires a full match
                    let regex = Regex::new(&format!("^(?:{key})$"))
                        .unwrap_or_else(|e| panic!("Invalid region pattern '{key}': {e}"));
                    self.patterns.push(Pattern {
                        key: key.to_string(),
                        regex,
                        factors: PueWue::default(),
                    });
                    self.patterns.len() - 1
                }
            };
            return &mut self.patterns[i].factors;
        }
        self.exact.entry(key.to_string()).or_default()
    }

    fn lookup(&self, region: &str, year: i32, factor: fn(&PueWue) -> &ByYear) -> Option<f64> {
        let exact = self
            .exact
            .get(region)
            .and_then(|f| for_year(factor(f), year));
        exact
            .or_else(|| {
                self.patterns
                    .iter()
                    .filter(|p| p.regex.is_match(region))
                    .find_map(|p| for_year(factor(&p.factors), year))
            })
            .or_else(|| self.global.as_ref().and_then(|f| for_year(factor(f), year)))
    }
}

/// The factors of every location known to SPRUCE.
pub struct LocationFactors {
    /// Grid carbon intensity in gCO2eq/kWh from Ember, keyed by (provider, region)
    intensity: HashMap<(String, String), ByYear>,
    pue_wue: HashMap<String, ProviderPueWue>,
    /// WRI water consumption factor in L/kWh, keyed by (provider, region)
    wcf: HashMap<(String, String), f64>,
}

/// Splits the data lines of a SPRUCE CSV file into trimmed fields, skipping comments and
/// blank lines. None of the files quote their fields.
fn rows(csv: &str) -> impl Iterator<Item = Vec<&str>> {
    csv.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split(',').map(str::trim).collect())
}

impl LocationFactors {
    fn load() -> Self {
        let mut intensity: HashMap<(String, String), ByYear> = HashMap::new();
        for fields in rows(EMBER_CSV) {
            // provider, region, year, gCO2_per_kWh
            let [provider, region, year, value] = fields[..] else {
                continue;
            };
            let (Ok(year), Ok(value)) = (year.parse(), value.parse()) else {
                continue;
            };
            intensity
                .entry((provider.to_string(), region.to_string()))
                .or_default()
                .insert(year, value);
        }

        let mut wcf = HashMap::new();
        for fields in rows(WCF_CSV) {
            // provider, region, wcf; the header line does not parse and is skipped
            let [provider, region, value] = fields[..] else {
                continue;
            };
            if let Ok(value) = value.parse() {
                wcf.insert((provider.to_string(), region.to_string()), value);
            }
        }

        let pue_wue = HashMap::from([
            (
                "azure".to_string(),
                ProviderPueWue::parse(AZURE_PUE_WUE_CSV),
            ),
            ("aws".to_string(), ProviderPueWue::parse(AWS_PUE_WUE_CSV)),
        ]);

        LocationFactors {
            intensity,
            pue_wue,
            wcf,
        }
    }

    pub fn instance() -> &'static LocationFactors {
        &INSTANCE
    }

    fn key(location: &Location) -> (String, String) {
        (location.cloud.clone(), location.region.clone())
    }

    /// Grid carbon intensity in gCO2eq/kWh.
    pub fn grid_carbon_intensity(&self, location: &Location, year: i32) -> Option<f64> {
        self.intensity
            .get(&Self::key(location))
            .and_then(|by_year| for_year(by_year, year))
    }

    /// Power Usage Effectiveness.
    pub fn pue(&self, location: &Location, year: i32) -> Option<f64> {
        self.pue_wue
            .get(&location.cloud)
            .and_then(|p| p.lookup(&location.region, year, |f| &f.pue))
    }

    /// Litres of water consumed on site for cooling per kWh of IT energy.
    pub fn wue(&self, location: &Location, year: i32) -> Option<f64> {
        self.pue_wue
            .get(&location.cloud)
            .and_then(|p| p.lookup(&location.region, year, |f| &f.wue))
    }

    /// Litres of water consumed per kWh of electricity generated.
    pub fn wcf(&self, location: &Location) -> Option<f64> {
        self.wcf.get(&Self::key(location)).copied()
    }
}
