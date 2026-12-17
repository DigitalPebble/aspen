// SPDX-License-Identifier: Apache-2.0

use crate::config::Config;
use crate::locations::{Location, LocationFactors};
use crate::model::{ActionsBill, UsageItem};

const STORAGE_UNIT: &str = "gigabytehours";
const GB_PER_TB: f64 = 1000.0;

/// Estimates the impact of each usage item with the defaults of `config.json`, which
/// stand for an average US data centre.
pub fn calculate_carbon_impact(bill: &mut ActionsBill) {
    estimate(bill, false);
}

/// Estimates the impact of each usage item with the factors of the location it ran in,
/// for the items whose `cloud` and `region` are set. Each factor without a figure for
/// that location, and every factor of the other items, comes from `config.json`.
pub fn calculate_carbon_impact_with_locations(bill: &mut ActionsBill) {
    estimate(bill, true);
}

/// The factors applied to one usage item.
struct Factors {
    pue: f64,
    grid_intensity: f64,
    wue: f64,
    wcf: f64,
}

fn factors_for(config: &Config, item: &UsageItem, use_locations: bool) -> Factors {
    let defaults = Factors {
        pue: config.pue,
        grid_intensity: config.grid_carbon_intensity,
        wue: config.wue,
        wcf: config.wcf,
    };
    let (true, Some(cloud), Some(region)) = (use_locations, &item.cloud, &item.region) else {
        return defaults;
    };
    let location = Location::new(cloud, region);
    // the date starts with the year; without one, the latest figures apply
    let year = item
        .date
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(i32::MAX);
    let located = LocationFactors::instance();
    Factors {
        pue: located.pue(&location, year).unwrap_or(defaults.pue),
        grid_intensity: located
            .grid_carbon_intensity(&location, year)
            .unwrap_or(defaults.grid_intensity),
        wue: located.wue(&location, year).unwrap_or(defaults.wue),
        wcf: located.wcf(&location).unwrap_or(defaults.wcf),
    }
}

fn estimate(bill: &mut ActionsBill, use_locations: bool) {
    let config = Config::instance();

    for item in &mut bill.usage_items {
        let Factors {
            pue,
            grid_intensity,
            wue,
            wcf,
        } = factors_for(config, item, use_locations);

        let unit = item.unit_type.to_lowercase();

        let energy_wh = if unit == "minutes" {
            let power_watts = match get_runner_power(config, &item.sku) {
                Some(w) => w,
                None => continue,
            };
            power_watts * (item.quantity / 60.0) * pue
        } else if unit == STORAGE_UNIT {
            let storage = match config.storage_skus.get(&item.sku.to_lowercase()) {
                Some(s) => s,
                None => continue,
            };
            storage.wh_per_tb_hour * (item.quantity / GB_PER_TB) * storage.replication * pue
        } else {
            continue;
        };

        let co2eq_g = energy_wh / 1000.0 * grid_intensity;

        // energy already includes the PUE, which is the basis of both water factors
        let water_cooling_l = energy_wh / 1000.0 * wue;
        let water_electricity_production_l = energy_wh / 1000.0 * wcf;

        item.water_cooling_l = Some(round6(water_cooling_l));
        item.water_electricity_production_l = Some(round6(water_electricity_production_l));
        item.energy_usage_wh = Some((energy_wh * 1000.0).round() / 1000.0);
        item.co2eq_g = Some((co2eq_g * 1000.0).round() / 1000.0);
    }
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn get_runner_power(config: &Config, sku: &str) -> Option<f64> {
    let runner = match sku {
        "Actions Linux ARM" => "ubuntu-arm",
        "Actions Linux" => "ubuntu",
        "Actions Linux Slim" => "ubuntu-slim",
        "Actions Windows ARM" => "windows-arm",
        "Actions Windows" => "windows",
        "Actions macOS 3-core" => "macos",
        "Actions macOS 4-core" => "macos-intel",
        _ => return None,
    };
    config.runner_power_consumption.get(runner).copied()
}
