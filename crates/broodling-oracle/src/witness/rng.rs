//! A claim about the RNG step (kernel spec 3.5).

use super::snap::Snap;
use super::{Claim, Outcome, listed, verdict};
use broodling_core::rng::Rng;

const LCG: &str = "kernel 3.5 rng seed follows the LCG";

/// Most draws one pair of dumps can be apart before the claim gives up on finding the link.
const MAX_DRAWS: u32 = 2_000_000;

pub fn claims(snaps: &[Snap]) -> Vec<Claim> {
    vec![Claim::new(LCG, lcg(snaps))]
}

/// The seed in each dump is reached from the previous dump's seed by repeated
/// `seed * 0x015A4E35 + 1`, so every change is some whole number of draws.
fn lcg(snaps: &[Snap]) -> Outcome {
    if snaps.len() < 2 {
        return Outcome::Skipped("fewer than two dumps".into());
    }
    let mut problems = Vec::new();
    let mut hops = Vec::new();
    for pair in snaps.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let mut rng = Rng::new(a.seed);
        let mut draws = 0u32;
        while rng.seed() != b.seed && draws < MAX_DRAWS {
            rng.draw();
            draws += 1;
        }
        if rng.seed() == b.seed {
            hops.push(format!("{}->{}:{draws}", a.step, b.step));
        } else {
            problems.push(format!(
                "{} ({:#010x}) -> {} ({:#010x}): not reached within {MAX_DRAWS} draws",
                a.label, a.seed, b.label, b.seed
            ));
        }
    }
    verdict(
        &problems,
        format!(
            "every dump's seed is a whole number of draws after the previous one's; draws per \
             hop (step->step:draws) {}",
            listed(&hops, 12)
        ),
    )
}
