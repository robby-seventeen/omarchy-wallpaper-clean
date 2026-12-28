#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use omarchy_wallpaper_clean::{Format, clean};

// FUZZ_FORMAT keeps a run on one decoder, so that each gets its full time.
fuzz_target!(|data: &[u8]| -> Corpus {
    let wanted = std::env::var("FUZZ_FORMAT").unwrap_or_default();
    match Format::detect(data) {
        Some(format) if wanted.is_empty() || format!("{format:?}") == wanted => {}
        _ => return Corpus::Reject,
    }
    if let Ok(png) = clean(data) {
        image::load_from_memory(&png).expect("output must be a valid PNG");
    }
    Corpus::Keep
});
