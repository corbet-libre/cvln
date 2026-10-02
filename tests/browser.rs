//! Execute the browser boundary itself; no browser transport is advertised.
#![cfg(target_arch = "wasm32")]
#[cfg(owned_browser_coverage)]
use browser_coverage_runtime as _;
use wasm_bindgen_test::*;
wasm_bindgen_test_configure!(run_in_browser);
#[wasm_bindgen_test]
fn browser_and_raw_import_remain_explicitly_unavailable() {
    assert_eq!(cvln::browser_https(), Err(cvln::Error::Unsupported));
    assert_eq!(cvln::signed_record_import(), Err(cvln::Error::Unsupported));
    assert_eq!(cvln::MAX_PAYLOAD, 32_768);
    for (error, name) in [
        (cvln::Error::Unsupported, "Unsupported"),
        (cvln::Error::AlreadyStarted, "AlreadyStarted"),
        (cvln::Error::Invalid, "Invalid"),
        (cvln::Error::Limit, "Limit"),
        (cvln::Error::Closed, "Closed"),
        (cvln::Error::Timeout, "Timeout"),
        (cvln::Error::Unavailable, "Unavailable"),
    ] {
        assert_eq!(
            error.to_string(),
            format!("Veilid operation failed: {name}")
        );
    }
}
