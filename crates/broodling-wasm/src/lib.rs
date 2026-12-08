//! Browser bindings for `broodling-survey`: how fast each base of a map mines, measured by
//! playing it in the engine.
//!
//! A browser has no threads, so a page runs a pool of Web Workers, each with its own wasm
//! instance holding the same map (`new MapSurvey(bytes)` in every worker), and hands them
//! small jobs: one patch, one worker count or one geyser per call. Every call returns the JSON
//! the `broodling-survey` command line writes for the same measurement, so the page can fill
//! in the report as results arrive, in any order.
//!
//! ```js
//! import init, { MapSurvey } from "./pkg/broodling_wasm.js";
//! await init();
//!
//! // The coordinator reads the map and lists the jobs.
//! const survey = new MapSurvey(mapBytes);
//! const bases = JSON.parse(survey.basesJson());
//! const base = bases[0];
//! //   base.minerals.length patches, base.geysers.length geysers,
//! //   base.workers the income curve's worker counts, base.gas_workers the gas curve's.
//!
//! // Each worker answers jobs like these (all indices count from 0):
//! const patch = JSON.parse(survey.patchJson(0, "terran", 3, "both")); // or null
//! const quick = JSON.parse(survey.patchJson(0, "terran", 3, "none", false)); // no setup
//! const income = JSON.parse(survey.incomeJson(0, "terran", 18));      // {workers, per_minute}
//! const gas = JSON.parse(survey.gasJson(0, "terran", 0, 3));          // {workers, per_minute}
//!
//! // To watch a measurement in the game:
//! const rep = survey.patchReplay(0, "terran", 3, "return");           // Uint8Array
//! const setup = survey.setupReplay(0, "terran", 3);                   // Uint8Array
//! ```
//!
//! Jobs for the same base and race are best sent to the same worker one after another: the
//! patch calls reuse the last one-worker field they built, so only the first call of a run
//! pays for setting the base up.
//!
//! The logic is in [`session`], plain Rust that reports failures as `String`s; the
//! `#[wasm_bindgen]` items here only convert them to JavaScript exceptions.

pub mod session;

use wasm_bindgen::prelude::*;

use session::Session;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// Sends a panic's message to `console.error`; otherwise the browser shows only "unreachable".
fn report_panics() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
    });
}

fn js_error(message: String) -> JsError {
    JsError::new(&message)
}

/// A map, read once, that measurements are asked of.
#[wasm_bindgen(js_name = MapSurvey)]
pub struct MapSurvey {
    session: Session,
}

#[wasm_bindgen(js_class = MapSurvey)]
impl MapSurvey {
    /// Reads a `.scm` or `.scx` file; throws if it is not a readable map.
    #[wasm_bindgen(constructor)]
    pub fn new(map_bytes: &[u8]) -> Result<MapSurvey, JsError> {
        report_panics();
        Ok(Self {
            session: Session::new(map_bytes).map_err(js_error)?,
        })
    }

    /// The map's width in tiles.
    #[wasm_bindgen(getter, js_name = widthTiles)]
    pub fn width_tiles(&self) -> u32 {
        u32::from(self.session.size_tiles().0)
    }

    /// The map's height in tiles.
    #[wasm_bindgen(getter, js_name = heightTiles)]
    pub fn height_tiles(&self) -> u32 {
        u32::from(self.session.size_tiles().1)
    }

    /// A JSON array with one object a base: the command line's base object (`number`, `name`,
    /// `start`, `depot`, `minerals`, `geysers`, and an empty `races`) with `workers`, the
    /// worker counts of the income curve, and `gas_workers`, those of the gas curve.
    #[wasm_bindgen(js_name = basesJson)]
    pub fn bases_json(&self) -> String {
        self.session.bases_json()
    }

    /// The game's minimap of the map, scaled up by `scale` (1 to 16). It needs no game assets.
    pub fn minimap(&self, scale: u32) -> Result<Minimap, JsError> {
        self.session
            .minimap(scale)
            .map(|image| Minimap { image })
            .map_err(js_error)
    }

    /// The minimap's terrain alone, without the dots of units, resources and start locations:
    /// a background to draw a base's own shapes on.
    pub fn terrain(&self, scale: u32) -> Result<Minimap, JsError> {
        self.session
            .terrain(scale)
            .map(|image| Minimap { image })
            .map_err(js_error)
    }

    /// One mineral patch's trip rates for one race at one base, as the command line's patch
    /// object (`{"plain":…,"return_cargo":…,"both":…,"setup":…}`), or `null` when the worker
    /// made no two deposits. `race` is `"terran"`, `"protoss"` or `"zerg"`; `boost` is
    /// `"none"`, `"return"` or `"both"`. The setup is measured unless `setup` is `false`, as
    /// the command line's `--setup off` leaves it out (`"setup":null`).
    #[wasm_bindgen(js_name = patchJson)]
    pub fn patch_json(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        boost: &str,
        setup: Option<bool>,
    ) -> Result<String, JsError> {
        self.session
            .patch_json(base, race, patch, boost, setup.unwrap_or(true))
            .map_err(js_error)
    }

    /// The minerals a minute of `workers` workers mining a base, as `{"workers":…,"per_minute":…}`
    /// averaged over the command line's seeds.
    #[wasm_bindgen(js_name = incomeJson)]
    pub fn income_json(&self, base: u32, race: &str, workers: u32) -> Result<String, JsError> {
        self.session
            .income_json(base, race, workers)
            .map_err(js_error)
    }

    /// The gas a minute of `workers` workers at one geyser, as `{"workers":…,"per_minute":…}`.
    #[wasm_bindgen(js_name = gasJson)]
    pub fn gas_json(
        &self,
        base: u32,
        race: &str,
        geyser: u32,
        workers: u32,
    ) -> Result<String, JsError> {
        self.session
            .gas_json(base, race, geyser, workers)
            .map_err(js_error)
    }

    /// A replay file of one worker on one patch, played with the commands the search finds.
    #[wasm_bindgen(js_name = patchReplay)]
    pub fn patch_replay(
        &self,
        base: u32,
        race: &str,
        patch: u32,
        boost: &str,
    ) -> Result<Vec<u8>, JsError> {
        self.session
            .patch_replay(base, race, patch, boost)
            .map_err(js_error)
    }

    /// A replay file of one worker on one patch with its setup: moved first to the point the
    /// setup found, where it found one, then sent to the patch.
    #[wasm_bindgen(js_name = setupReplay)]
    pub fn setup_replay(&self, base: u32, race: &str, patch: u32) -> Result<Vec<u8>, JsError> {
        self.session
            .setup_replay(base, race, patch)
            .map_err(js_error)
    }

    /// A replay file of `workers` workers sent to mine and left alone for `frames` frames.
    #[wasm_bindgen(js_name = workersReplay)]
    pub fn workers_replay(
        &self,
        base: u32,
        race: &str,
        workers: u32,
        frames: u32,
    ) -> Result<Vec<u8>, JsError> {
        self.session
            .workers_replay(base, race, workers, frames)
            .map_err(js_error)
    }
}

/// A minimap image.
#[wasm_bindgen]
pub struct Minimap {
    image: session::MinimapImage,
}

#[wasm_bindgen]
impl Minimap {
    /// Width in pixels.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.image.width
    }

    /// Height in pixels.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.image.height
    }

    /// The pixels, four bytes (red, green, blue, alpha) each, row by row. Every read copies
    /// the image, so keep the result.
    #[wasm_bindgen(getter)]
    pub fn rgba(&self) -> Vec<u8> {
        self.image.rgba.clone()
    }
}
