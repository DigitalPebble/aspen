// SPDX-License-Identifier: Apache-2.0

//! Lookups in the SPRUCE files under resources/spruce. The expected figures are read
//! from those files, so they need updating when scripts/update-spruce-data.sh changes them.

use aspen::locations::{Location, LocationFactors};

fn factors() -> &'static LocationFactors {
    LocationFactors::instance()
}

fn azure(region: &str) -> Location {
    Location::new("Azure", region)
}

fn aws(region: &str) -> Location {
    Location::new("AWS", region)
}

#[test]
fn provider_is_matched_in_lower_case() {
    assert_eq!(azure("westus2").cloud, "azure");
    assert_eq!(aws("us-east-1").cloud, "aws");
}

#[test]
fn grid_intensity_for_the_year_of_the_usage() {
    let f = factors();
    assert_eq!(
        f.grid_carbon_intensity(&azure("northcentralus"), 2025),
        Some(247.234)
    );
    assert_eq!(
        f.grid_carbon_intensity(&azure("northcentralus"), 2023),
        Some(236.383)
    );
    assert_eq!(
        f.grid_carbon_intensity(&aws("us-east-1"), 2024),
        Some(350.842)
    );
}

#[test]
fn grid_intensity_falls_back_to_the_closest_earlier_year_then_the_first() {
    let f = factors();
    // Ember lags behind: a later year gets the latest figure
    assert_eq!(
        f.grid_carbon_intensity(&azure("northcentralus"), 2026),
        Some(247.234)
    );
    // before the first year published, the first one
    assert_eq!(
        f.grid_carbon_intensity(&azure("northcentralus"), 2010),
        Some(270.672)
    );
}

#[test]
fn unknown_locations_have_no_figures() {
    let f = factors();
    let nowhere = azure("nowhere");
    assert_eq!(f.grid_carbon_intensity(&nowhere, 2025), None);
    assert_eq!(f.pue(&nowhere, 2025), None);
    assert_eq!(f.wue(&nowhere, 2025), None);
    assert_eq!(f.wcf(&nowhere), None);
    // no PUE or WUE file for other providers
    assert_eq!(f.pue(&Location::new("GCP", "us-central1"), 2025), None);
}

#[test]
fn azure_pue_and_wue_apply_to_every_year() {
    let f = factors();
    for year in [2020, 2025, 2030] {
        assert_eq!(f.pue(&azure("northcentralus"), year), Some(1.16));
        assert_eq!(f.wue(&azure("northcentralus"), year), Some(0.34));
    }
}

#[test]
fn aws_pue_and_wue_by_region_and_year() {
    let f = factors();
    assert_eq!(f.pue(&aws("us-east-1"), 2022), Some(1.16));
    assert_eq!(f.pue(&aws("us-east-1"), 2025), Some(1.15));
    assert_eq!(f.wue(&aws("us-east-1"), 2025), Some(0.06));
    // AWS published no WUE for us-east-1 before 2024: the first year of the region applies
    assert_eq!(f.wue(&aws("us-east-1"), 2022), Some(0.12));
}

#[test]
fn aws_falls_back_to_the_geography_then_global() {
    let f = factors();
    // no row for this region: the North America average, `(us|ca|mx)-.+`
    assert_eq!(f.pue(&aws("us-nowhere-9"), 2025), Some(1.14));
    assert_eq!(f.wue(&aws("us-nowhere-9"), 2025), Some(0.08));
    // a pattern must match the whole region id, so this one gets the GLOBAL WUE
    assert_eq!(f.wue(&aws("xus-nowhere-9"), 2025), Some(0.12));
    // the Africa average has no WUE: the GLOBAL one applies
    assert_eq!(f.pue(&aws("af-nowhere-9"), 2025), Some(1.19));
    assert_eq!(f.wue(&aws("af-nowhere-9"), 2025), Some(0.12));
}

#[test]
fn wcf_by_region() {
    let f = factors();
    assert_eq!(f.wcf(&azure("northcentralus")), Some(2.219776));
    assert_eq!(f.wcf(&aws("us-east-1")), Some(2.312704));
}
