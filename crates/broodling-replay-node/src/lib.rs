//! Playing a whole replay from Node.js, to learn how the game ended.
//!
//! A replay file does not say who won. Brood War decides that as it plays, from who left and who
//! was eliminated, so this plays the replay in the engine and reports the result the game had
//! given each player by the last frame.
//!
//! The logic is in [`outcome`], plain Rust. The functions here are for `index.js`, and how they
//! work comes from having to survive `Worker.terminate()`, which can come at any moment:
//!
//! - A thread can only be stopped while it runs JavaScript, so a game is played some frames a
//!   call.
//! - Once a thread is being stopped, every Node-API call that could run JavaScript fails: making or
//!   reading an object, or throwing. Neon panics when one does, and that aborts the process. So
//!   these functions take and return only plain values, and the game stays on this side.
//!   `index.js` throws the errors and builds the result.

pub mod outcome;

use std::cell::RefCell;
use std::fmt::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};

use neon::prelude::*;
use neon::types::buffer::TypedArray;

use outcome::ReplayGame;

thread_local! {
    /// The game this thread is playing.
    static GAME: RefCell<Option<ReplayGame>> = const { RefCell::new(None) };
}

/// Runs `f`, with a panic turned into an error.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("unknown panic");
        Err(format!("the engine panicked: {message}"))
    })
}

/// `start(data: Uint8Array): string | undefined`, an error if the replay can't be played.
fn start(mut cx: FunctionContext) -> JsResult<JsValue> {
    let data = cx.argument::<JsTypedArray<u8>>(0)?;
    let started = guarded(|| ReplayGame::start(data.as_slice(&cx)));
    Ok(match started {
        Ok(game) => {
            GAME.set(Some(game));
            cx.undefined().upcast()
        }
        Err(e) => cx.string(e).upcast(),
    })
}

/// `advance(frames: number): boolean | string`, whether the replay has reached its end, or an
/// error that ended the game.
fn advance(mut cx: FunctionContext) -> JsResult<JsValue> {
    let frames = cx.argument::<JsNumber>(0)?.value(&mut cx) as u32;
    // Out of its place while it plays, so that a game that panicked is gone
    let advanced = guarded(|| {
        let mut game = GAME.take().ok_or("no game was started")?;
        let ended = game.advance(frames);
        GAME.set(Some(game));
        Ok(ended)
    });
    Ok(match advanced {
        Ok(ended) => cx.boolean(ended).upcast(),
        Err(e) => cx.string(e).upcast(),
    })
}

/// `finish(): string`, the `ReplayOutcome` as JSON. Lets go of the game.
fn finish(mut cx: FunctionContext) -> JsResult<JsString> {
    let json = GAME.take().map_or_else(
        || "null".to_owned(),
        |game| {
            let outcome = game.outcome();
            let mut players = String::new();
            for player in &outcome.players {
                let comma = if players.is_empty() { "" } else { "," };
                let (slot, result) = (player.slot, player.result.name());
                // Writing to a string cannot fail
                let _ = write!(players, r#"{comma}{{"slot":{slot},"result":"{result}"}}"#);
            }
            let (frames, exact) = (outcome.frames, outcome.exact);
            format!(r#"{{"frames":{frames},"exact":{exact},"players":[{players}]}}"#)
        },
    );
    Ok(cx.string(json))
}

#[neon::main]
fn main(mut cx: ModuleContext) -> NeonResult<()> {
    cx.export_function("start", start)?;
    cx.export_function("advance", advance)?;
    cx.export_function("finish", finish)?;
    Ok(())
}
