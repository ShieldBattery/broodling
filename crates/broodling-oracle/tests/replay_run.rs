//! Whole replays against the real game: each capture with dumps past the early steps is played
//! from `Game::start` with the replay's commands, and compared at every dump in order (after the
//! object step for `objects`, after the trigger step for `frame_end`). Prints per dump the draw
//! counts from the seed for the game and the engine and the failing classes, then the first frame
//! the run was flagged inexact (with the reason) and the first dump that differs. Run with
//! `--release -- --nocapture`. The run itself is `broodling_oracle::replay`, which the `audit`
//! binary shares.
//!
//! [`FRONTIERS`] holds, per capture, the last dump frame that must match with no inexactness. It
//! only ever moves forward. The run stops a few dumps after the first difference unless
//! `BROODLING_ALL=1` is set; `BROODLING_UNTIL=<frame>` stops it at a frame, and
//! `BROODLING_CAPTURE=<name>` runs one capture. A capture without a frontier is run and printed
//! (a panic included) but cannot fail the test. Captures run in parallel, each printed whole in
//! name order (`BROODLING_TEST_THREADS` sets the workers).

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::replay::{self, Options, Outcome};
use broodling_oracle::snapshot::Snapshot;

/// `(capture, frame)`: every dump up to and including `frame` equals the real game, and nothing
/// before it left the exact contract.
const FRONTIERS: &[(&str, u32)] = &[
    ("fix3404-f1470", 1530),
    ("polestar-long", 14500),
    ("polestar-f3700", 3800),
    ("polestar-f3800", 3900),
    ("polestar-f4395", 4600),
    ("polestar-f4595", 4800),
    ("polestar-f5095", 5200),
    ("polestar-f6295", 6400),
    ("polestar-f7095", 7300),
    ("polestar-f9895", 10000),
    ("polestar-f10495", 10600),
    ("polestar-f11995", 12099),
    ("polestar-f13545", 13799),
    ("polestar-f14095", 14199),
    ("polestar-f14495", 14575),
    ("fs2v2-long", 10800),
    ("fs2v2-f5295", 5400),
    ("fs2v2-f9795", 9899),
    ("fs2v2-f10745", 10835),
    ("dlair-long", 12200),
    ("dlair-f10695", 10799),
    ("anthem-long", 14200),
    ("anthem-f2900", 3000),
    ("anthem-f2700", 7500),
    ("anthem-f10895", 11000),
    ("anthem-f14195", 14273),
    ("tvz-long", 18400),
    ("tvz-f8295", 8400),
    ("tvz-f11495", 11599),
    ("tvz-f13995", 14078),
    ("tvz-f16295", 16399),
    ("tvz-f16790", 16865),
    ("pvz-long", 19200),
    ("tvz2-long", 30600),
    ("tvz2-windows", 30400),
    ("tvt-long", 28400),
    ("tvt-windows", 14060),
    ("ptz-long", 12400),
    ("ptz-windows", 11290),
    ("pvz-f12170", 12260),
    ("pvz-f9295", 9600),
    ("pvt-long", 26500),
    ("ffa7-long", 15200),
    ("ffa7-windows", 13900),
    ("pvp-long", 10700),
    ("mix-long", 43900),
    ("tvp-long", 36300),
    ("mix-f9495", 9600),
    ("mix-f0001", 105),
    ("ffa8-long", 45900),
    ("ffa8-windows", 17900),
    ("ffa8-f23655", 23719),
    ("ffa8-f36800", 36899),
    ("team11-long", 31300),
    ("polestar-sb-opening", 400),
    ("polestar-sb-f4395", 4600),
    ("polestar-sb-f14495", 14575),
    ("sbteam-full", 8700),
    ("sbteam2-flags", 130),
    ("dlair-sb-end", 12300),
    ("fs2v2-sb-end", 10836),
    ("ffa7-sb-end", 15300),
    ("tvz-sb-end", 18423),
    ("pvt-sb-end", 26500),
    ("pvz-sb-end", 19208),
    ("ptz-sb-end", 12471),
    ("pvp-sb-end", 10702),
    ("polestar-ctx-f4395", 4600),
    ("cv-ctx-f27400", 27500),
    ("anthem-sb-f14195", 14273),
    ("cv-long", 30800),
    ("cv-f25330", 25530),
    ("cv-f27400", 27600),
    ("cv-f30440", 30720),
    ("tvp-f20160", 20390),
    ("tvb6-long", 47300),
    ("mael-windows", 20609),
    ("hallu-windows", 20599),
    ("tvb6-nuke", 28959),
    ("cxaddon-windows", 6001),
    ("landq-windows", 4255),
    ("taucross-f6795", 6950),
    ("nostalgia-f7660", 7860),
    ("nydus-f27150", 27300),
    ("nydus3-f18445", 22480),
    ("noexit-f18490", 18640),
    ("turret23-long", 23000),
    ("turret23-f17810", 17819),
    ("turret23-f23360", 23379),
    ("turret-f23760", 23900),
    ("turret30-long", 29500),
    ("turret30-f24870", 24879),
    ("turret-f30430", 30560),
    ("tvb6-f47220", 47298),
    ("cocoon-f14630", 14830),
    ("acid-f19400", 19600),
    ("burrow-f20630", 20830),
    ("unburrow-f17240", 17440),
    ("lurkmorph-f48690", 48890),
    ("audit6-f11630", 11641),
    ("audit746-f16000", 16043),
    ("audit4973-f9500", 9589),
    ("audit5063-f27740", 27759),
    ("sbobs-f0", 883),
    ("audit4901-f34900", 34919),
    ("cancel-f590", 620),
    ("restore-f22690", 22890),
    ("yamato-f46390", 46590),
    ("yamato-f46590", 46790),
    ("yamato2-f57250", 57450),
    ("battery-f5500", 5580),
    ("battery-f6570", 6700),
    ("cstop-f23390", 23500),
    ("rstop-f16790", 16870),
    ("scarab-f10100", 10250),
    ("spore-f30300", 30420),
    ("hash-pvz", 19150),
    ("hash-ffa7", 15250),
    ("hash-sbteam", 1345),
    // Use Map Settings, whole replays (`map-settings.md` 6).
    ("ums-4683-full", 251),
    ("ums-4666-full", 561),
    ("ums-4910-full", 5640),
    ("ums-4918-full", 19130),
    ("ums-4223-f500", 700),
    ("ums-4223-trap", 4697),
    ("ums-4224-trap", 4790),
    ("ums-4830-run", 27990),
    ("ums-4851-run", 43433),
    ("ums-4931-run", 6703),
    ("scn-replay-local-player", 28),
    ("scn-replay-viewer-start", 28),
    ("scn-defeat-vision", 558),
    ("scn-shared-control", 300),
    ("scn-neutral-idle", 296),
    ("scn-rescue", 118),
    ("scn-unstarted-morph", 55),
    ("scn-unstarted-morph-control", 55),
    ("scn-cloaked-scourge-death", 55),
    ("scn-robotic-target", 60),
    ("scn-hallucinated-hangar", 1353),
    ("scn-query-generation", 48),
    ("scn-query-third-search", 48),
    ("scn-sap-first-run", 168),
    ("scn-stale-target-addon", 121),
    ("scn-cloak-targeted", 30),
    ("scn-hotkey-full-last", 14),
    ("scn-build-0x24", 30),
    ("scn-build-0x20", 56),
    ("scn-powerup-own", 16),
    ("scn-nuke-nonsilo", 16),
    ("scn-creep-stop", 24),
    ("scn-order-nothing", 30),
    ("scn-hangar-attack", 108),
    ("scn-turret-no-slot", 30),
    ("scn-hallucination-reaver", 108),
    ("scn-cancel-nuke-train", 45),
    ("scn-egg-twin-effects", 138),
    ("scn-waiting-worker-disabled", 1126),
    ("scn-irradiate-loaded", 116),
    ("scn-infested-terran", 108),
    ("scn-infest", 206),
    ("scn-map-units", 35),
    ("scn-ai-guard-replace", 1098),
    ("scn-ai-guard-return", 300),
    ("scn-ai-abilities", 890),
    ("scn-ai-abilities-p2", 697),
    ("scn-victory-none", 35),
    ("scn-ctf-game", 9943),
    ("scn-sudden-death", 131),
    ("scn-slaughter", 14404),
    ("scn-greed", 66),
    ("scn-powerup-triggers", 70),
    ("scn-powerups", 190),
    ("scn-ctf", 12832),
    ("scn-doodad-turret", 23090),
    ("cheat-corpus-3566", 3560),
    ("cheat-corpus-2000", 1995),
    ("scn-cheat-power", 50),
    ("scn-cheat-results", 97),
    ("scn-cheat-vision", 322),
    ("scn-cheat-requirements", 40),
    ("scn-cheat-gathering", 60),
    ("scn-cheat-cwal", 127),
    ("scn-cheat-grants", 22),
    ("scn-viewer-waits", 300),
    ("scn-move-building", 60),
    ("scn-hangar-full-pool", 6),
    ("scn-offmap-building", 6),
    ("scn-doodad-state", 86),
    ("scn-door-ai-reset", 320),
    ("scn-resource-amount", 4),
    ("scn-trig-eud-cmp12", 4),
    ("scn-trig-none", 96),
    // Several TRIG sections, read in file order into one list.
    ("scn-trigsplit-control-obj", 10),
    ("scn-trigsplit-empty-obj", 10),
    ("scn-trigsplit-three", 10),
    ("scn-trigsplit-two-obj", 10),
    ("scn-trig-extreme-locations", 4),
    ("scn-cancel-nuke", 90),
    ("scn-restoration", 100),
    ("scn-creep-pool", 100),
    ("scn-nydus-no-room", 37),
    ("scn-nydus-exit-refused", 11),
    ("scn-cast-disabled", 1095),
    ("scn-battery-disabled", 40),
    ("scn-burrow-effects", 91),
    ("scn-emp-hallucination", 67),
    ("scn-ensnare", 623),
    ("scn-mine-burrowed", 104),
    ("scn-medic-patrol", 117),
    ("scn-feedback", 29),
    ("scn-lockdown", 1071),
    ("ums-4932-run", 9467),
    ("ums-4938-run", 22631),
    // Computer players (`computer-ai.md`): openings dumped every frame, then whole short games.
    ("ai-2906", 312),
    ("ai-4138", 381),
    ("ai-3027", 439),
    ("ai-262", 687),
    ("ai-1536", 550),
    ("ai-2495", 1162),
    ("ai-2604", 337),
    ("ai-265", 1301),
    ("ai-832", 80),
    ("ai2840-f1100", 1200),
    ("ai2840-f1168", 1176),
    ("aiaudit-1061", 159),
    ("aiaudit-1434", 325),
    ("aiaudit-192", 149),
    ("aiaudit-2159", 220),
    ("aiaudit-2317", 288),
    ("aiaudit-2320", 238),
    ("aiaudit-2324", 241),
    ("aiaudit-2487", 253),
    ("aiaudit-2498", 851),
    ("aiaudit-2576", 393),
    ("aiaudit-2715", 243),
    ("aiaudit-2716", 1076),
    ("aiaudit-2771", 455),
    ("aiaudit-2827", 745),
    ("aiaudit-2840", 1323),
    ("aiaudit-3495", 504),
    ("aiaudit-3535", 252),
    ("aiaudit-3799", 448),
    ("aiaudit-3814", 429),
    ("aiaudit-3982", 202),
    ("aiaudit-400", 342),
    ("aiaudit-4018", 534),
    ("aiaudit-405", 752),
    ("aiaudit-4424", 985),
    ("aiaudit-4457", 1259),
    ("aiaudit-76", 541),
    ("aiaudit-856", 286),
    ("aiaudit-918", 903),
    ("aud-2603-f500", 517),
    ("aud-4172-f1905", 1916),
    // A2: the first army; sparse games, dense windows and a random sample (a2s).
    ("a2-1666", 2700),
    ("a2-1666-f900", 1000),
    ("a2-194", 7043),
    ("a2-194-f800", 900),
    ("a2-220", 1283),
    ("a2-2208", 2224),
    ("a2-267", 3636),
    ("a2-267-f3600", 3636),
    ("a2-2791", 2800),
    ("a2-2791-f900", 1000),
    ("a2-2820", 2035),
    ("a2-296", 2940),
    ("a2-296-f2400", 2500),
    ("a2-3641", 1756),
    ("a2-3641-f1400", 1500),
    ("a2-404", 1724),
    ("a2-4325", 441),
    ("a2-535", 2222),
    ("a2-603", 2893),
    ("a2-603-f2400", 2500),
    ("a2-817", 3240),
    ("a2s-1066", 7531),
    ("a2s-1714", 3120),
    ("a2s-1813", 2441),
    ("a2s-199", 2359),
    ("a2s-2188", 3117),
    ("a2s-2275", 2544),
    ("a2s-2473", 2886),
    ("a2s-2496", 7666),
    ("a2s-268", 2767),
    ("a2s-2725", 2571),
    ("a2s-276", 3674),
    ("a2s-2909", 3394),
    ("a2s-3036", 4748),
    ("a2s-3037", 4826),
    ("a2s-3528", 3134),
    ("a2s-3532", 4055),
    ("a2s-3759", 2442),
    ("a2s-3968", 4467),
    ("a2s-422", 4312),
    ("a2s-4257", 3872),
    ("a2s-4274", 3006),
    ("a2s-4275", 3065),
    ("a2s-4290", 2030),
    ("a2s-4293", 4116),
    ("a2s-4304", 3999),
    ("a2s-4313", 2343),
    ("a2s-4414", 2783),
    ("a2s-4428", 3668),
    ("a2s-4473", 2317),
    ("a2s-51", 3687),
    ("a2s-913", 4033),
    ("aud-24-f4000", 4200),
    ("aud-24-f4201", 4208),
    ("aud-28-f8500", 8500),
    ("aud-28-f9203", 9201),
    ("aud-391-f4780", 5000),
    ("aud-391-f4821", 4845),
    ("aud-3860-f5550", 6103),
    ("aud-3943-f10910", 10992),
    ("aud-5097-f11780", 26424),
    ("aud-4692-f13000", 13500),
    ("aud-4692-f13040", 13050),
    ("aud-3955-f500", 1000),
    ("aud-4065-f4030", 4030),
    ("aud-4065-f4500", 4500),
    ("aud-4151-f5000", 5460),
    ("aud-4151-f5451", 5460),
    ("aud-4152-f4010", 4010),
    ("aud-4152-f4500", 4500),
    ("aud-4152-f5455", 5455),
    ("aud-4152-f5460", 5810),
    ("aud-4152-f5811", 6000),
    ("aud-4154-f500", 1000),
    ("aud-4172-f1500", 2000),
    ("aud-4196-f9238", 9238),
    ("aud-4225-f0", 600),
    ("aud-4228-f6790", 6790),
    ("aud-4228-f7000", 7000),
    ("aud-4228-f9035", 9035),
    ("aud-4228-f9295", 9500),
    ("aud-4314-f6720", 6720),
    ("aud-4314-f7000", 7000),
    ("aud-4314-f7875", 7875),
    ("aud-4692-f9500", 9790),
    ("aud-4692-f9781", 9790),
    ("aud-5105-f0", 60),
    ("ai-5105", 2),
    ("aud-661-f4600", 7508),
    ("aud-900-f0", 20),
    // Script and spending paths, in dense windows.
    ("aud-2478-f14600", 14700),
    ("aud-18-f13150", 13250),
    ("aud-21-f9700", 9800),
    ("aud-277-f15000", 15100),
    ("aud-22-f18300", 18500),
    ("aud-22-f18440", 18450),
    ("aud-2259-f7850", 7950),
    ("aud-4711-f8800", 8900),
    ("aud-28-f9200", 9300),
    ("aud-818-f5280", 5380),
    ("aud-818-f6000", 6500),
    ("aud-818-f6246", 6250),
    ("aud-185-f0", 40),
    ("aud-4692-f22000", 22500),
    ("aud-4692-f22200", 22225),
    ("aud-4692-f22239", 22483),
    ("aud-4692-f24000", 24500),
    ("aud-22-f26383", 29511),
    ("aud-277-f17099", 17323),
    ("aud-4342-f19694", 32600),
    ("aud-4342-f39290", 39500),
    ("aud-4342-f39545", 40500),
    ("aud-4342-f44310", 49000),
    ("aud-4342-f49000", 50000),
    ("aud-4342-f49600", 49650),
    ("aud-4342-f49605", 49612),
    ("aud-4342-f51000", 52000),
    ("aud-4342-f51050", 51110),
    ("aud-4342-f58000", 59000),
    ("aud-4342-f58955", 59200),
    ("aud-4342-f60000", 61000),
    ("aud-4342-f60425", 61000),
    ("aud-4342-f70249", 72125),
    ("aud-4342-f73515", 74000),
    ("scn-r5-probe-unload", 11736),
    ("scn-r5-gather-refused", 14500),
    ("scn-r5-lurker-supply", 11192),
    ("aud-5105-f209", 470),
    ("scn-ai-script-area", 118),
    ("scn-ai-detection", 290),
    // Staged computer paths: the Order trigger on guards, a Comsat's scan for detection, a
    // computer Nuclear Silo and SCVs boarding, a campaign AI's Bunker upkeep and attack region,
    // the Observer request, a neutral passenger's Pick Up, a computer Ghost's Nuclear Strike.
    ("scn-ai-trigger-guard", 398),
    ("scn-ai-detection-scan", 288),
    ("scn-ai-terran-town", 375),
    ("scn-ai-bunker-campaign", 298),
    ("scn-ai-attack-campaign", 1098),
    ("scn-ai-observer", 398),
    ("scn-ai-neutral-pickup", 398),
    ("scn-ai-nuke", 757),
    // A computer Siege Tank's modes: a tank-mode turret's siege decision (65), a sieged tank
    // unsieging for a target inside its minimum range (8), and holding with another in range (8).
    ("scn-ai-tank-siege", 152),
    ("scn-ai-tank-unsiege", 212),
    ("scn-ai-tank-retarget", 102),
    ("scn-r3-ai-tank-siege", 80),
    // Tanks with military AI: unsieging for their military order (5763), sieging by the race
    // tail at their staging region (5917).
    ("scn-ai-tank-military", 5947),
    // An attack region retargeting (state 9), a computer unit's decloak and a computer Wraith's
    // detector bonus.
    ("scn-ai-state9", 1098),
    ("scn-ai-cloak", 297),
    ("scn-ai-wraith-detector", 297),
    // The trigger utility scripts: alliances, rescuable, Dark Templars, a valued area, patrol,
    // Nuclear Strike, Recall, and a human's Disruption Web in a game with no computer.
    ("scn-ai-util-alliance", 118),
    ("scn-ai-util-rescue", 118),
    ("scn-ai-util-movedt", 398),
    ("scn-ai-util-value", 398),
    ("scn-ai-util-patrol", 298),
    ("scn-ai-util-nuke", 778),
    ("scn-ai-util-recall", 298),
    ("scn-ai-util-web", 198),
    // Opcodes only the campaign scripts hold, each through the stock script reaching it first:
    // TB2A's nukes and seed, TSUP's money, ZB1F's help, ZB3A's resource test, ZB6A's watch.
    ("scn-ai-camp-nuke", 1543),
    ("scn-ai-camp-money", 118),
    ("scn-ai-camp-help", 118),
    ("scn-ai-camp-enemyres", 298),
    ("scn-ai-camp-watch", 198),
    // The scripts any player runs, for humans in games with no computer: shared vision on and
    // off deciding detection, EnTr, and PB3F's Disruption Web.
    ("scn-ai-human-vision", 202),
    ("scn-ai-human-entr", 198),
    ("scn-ai-human-pb3f", 198),
    // A trigger's point off the map: its region 0 for VluA, guard homes and a guard request.
    ("scn-ai-offmap", 398),
    // Attacks: prepared, gathered, launched and followed; sparse games and dense windows.
    ("atk-18", 13000),
    ("atk-22", 12500),
    ("atk-3597", 15598),
    ("atk-413", 15859),
    ("atk-417", 15868),
    ("atk-4173", 13449),
    ("atk-4291", 10506),
    ("atk-815", 9001),
    ("aud-4173-f9380", 9500),
    ("aud-815-f8900", 9001),
    // Spell casts, then the staged casts of each race.
    ("aud-4418-f18960", 19200),
    ("scn-ai-spells-t", 397),
    ("scn-ai-spells-t2", 397),
    ("scn-ai-spells-p", 297),
    ("scn-ai-spells-p2", 297),
    ("scn-ai-spells-z", 397),
    // The rest of the casts: EMP refused and cast, Matrix, Ensnare, Mind Control and the cached
    // Medic's map-wide Restoration, Maelstrom, Stasis Field, Recall.
    ("scn-ai-spells-v", 297),
    ("scn-ai-spells-v2", 297),
    ("scn-ai-spells-q", 297),
    ("scn-ai-spells-mc", 297),
    ("scn-ai-spells-m", 297),
    ("scn-ai-spells-s", 297),
    ("scn-ai-spells-r", 297),
    // Bunkers and turrets.
    ("aud-2076-f6540", 7095),
    ("aud-2865-f8365", 8380),
    ("aud-4408-f9720", 9735),
    ("aud-1663-f9670", 9690),
    ("aud-2865-f9480", 9500),
    ("aud-3404-f9300", 9320),
    ("aud-2076-f10650", 10665),
    // The 64-bit client (`assets/oracle/x64`), with its own client rules.
    ("x64/scn-robotic-target", 60),
    ("x64/aud-22-f18440", 18450),
    // The enrolled scenarios on the 64-bit client, each matching to its last dump.
    ("x64/scn-ai-abilities", 890),
    ("x64/scn-ai-abilities-p2", 697),
    ("x64/scn-ai-attack-campaign", 1098),
    ("x64/scn-ai-bunker-campaign", 298),
    ("x64/scn-ai-camp-enemyres", 298),
    ("x64/scn-ai-camp-help", 118),
    ("x64/scn-ai-camp-money", 118),
    ("x64/scn-ai-camp-nuke", 1543),
    ("x64/scn-ai-camp-watch", 198),
    ("x64/scn-ai-cloak", 297),
    ("x64/scn-ai-detection", 290),
    ("x64/scn-ai-detection-scan", 288),
    ("x64/scn-ai-guard-replace", 1098),
    ("x64/scn-ai-guard-return", 300),
    ("x64/scn-ai-neutral-pickup", 398),
    ("x64/scn-ai-nuke", 757),
    ("x64/scn-ai-observer", 398),
    ("x64/scn-ai-script-area", 118),
    ("x64/scn-ai-spells-m", 297),
    ("x64/scn-ai-spells-mc", 297),
    ("x64/scn-ai-spells-p", 297),
    ("x64/scn-ai-spells-p2", 297),
    ("x64/scn-ai-spells-q", 297),
    ("x64/scn-ai-spells-r", 297),
    ("x64/scn-ai-spells-s", 297),
    ("x64/scn-ai-spells-t", 397),
    ("x64/scn-ai-spells-t2", 397),
    ("x64/scn-ai-spells-v", 297),
    ("x64/scn-ai-spells-v2", 297),
    ("x64/scn-ai-spells-z", 397),
    ("x64/scn-ai-state9", 1098),
    ("x64/scn-ai-tank-military", 5947),
    ("x64/scn-ai-tank-retarget", 102),
    ("x64/scn-ai-tank-siege", 152),
    ("x64/scn-ai-tank-unsiege", 212),
    ("x64/scn-ai-terran-town", 375),
    ("x64/scn-ai-trigger-guard", 398),
    ("x64/scn-ai-util-alliance", 118),
    ("x64/scn-ai-util-movedt", 398),
    ("x64/scn-ai-util-nuke", 778),
    ("x64/scn-ai-util-patrol", 298),
    ("x64/scn-ai-util-recall", 298),
    ("x64/scn-ai-util-rescue", 118),
    ("x64/scn-ai-util-value", 398),
    ("x64/scn-ai-util-web", 198),
    ("x64/scn-ai-wraith-detector", 297),
    ("x64/scn-battery-disabled", 40),
    ("x64/scn-build-0x20", 56),
    ("x64/scn-build-0x24", 30),
    ("x64/scn-burrow-effects", 91),
    ("x64/scn-cancel-nuke", 90),
    ("x64/scn-cancel-nuke-train", 45),
    ("x64/scn-cast-disabled", 1095),
    ("x64/scn-cheat-cwal", 127),
    ("x64/scn-cheat-gathering", 60),
    ("x64/scn-cheat-grants", 22),
    ("x64/scn-cheat-power", 50),
    ("x64/scn-cheat-requirements", 40),
    ("x64/scn-cheat-results", 97),
    ("x64/scn-cheat-vision", 322),
    ("x64/scn-cloak-targeted", 30),
    ("x64/scn-cloaked-scourge-death", 55),
    ("x64/scn-creep-pool", 100),
    ("x64/scn-creep-stop", 24),
    ("x64/scn-ctf", 12832),
    ("x64/scn-ctf-game", 9943),
    ("x64/scn-defeat-vision", 558),
    ("x64/scn-doodad-state", 86),
    ("x64/scn-doodad-turret", 23090),
    ("x64/scn-egg-twin-effects", 138),
    ("x64/scn-emp-hallucination", 67),
    ("x64/scn-ensnare", 623),
    ("x64/scn-feedback", 29),
    ("x64/scn-greed", 66),
    ("x64/scn-hallucinated-hangar", 1353),
    ("x64/scn-hallucination-reaver", 108),
    ("x64/scn-hangar-attack", 108),
    ("x64/scn-hotkey-full-last", 14),
    ("x64/scn-infest", 206),
    ("x64/scn-infested-terran", 108),
    ("x64/scn-irradiate-loaded", 116),
    ("x64/scn-lockdown", 1071),
    ("x64/scn-map-units", 35),
    ("x64/scn-medic-patrol", 117),
    ("x64/scn-mine-burrowed", 104),
    ("x64/scn-move-building", 60),
    ("x64/scn-nuke-nonsilo", 16),
    ("x64/scn-nydus-exit-refused", 11),
    ("x64/scn-nydus-no-room", 37),
    ("x64/scn-order-nothing", 30),
    ("x64/scn-powerup-own", 16),
    ("x64/scn-powerup-triggers", 70),
    ("x64/scn-powerups", 190),
    ("x64/scn-query-generation", 48),
    ("x64/scn-query-third-search", 48),
    ("x64/scn-r3-ai-tank-siege", 80),
    ("x64/scn-resource-amount", 4),
    ("x64/scn-restoration", 100),
    ("x64/scn-sap-first-run", 168),
    ("x64/scn-shared-control", 300),
    ("x64/scn-slaughter", 14404),
    ("x64/scn-stale-target-addon", 121),
    ("x64/scn-sudden-death", 131),
    ("x64/scn-turret-no-slot", 30),
    ("x64/scn-victory-none", 35),
    ("x64/scn-viewer-waits", 300),
    ("x64/scn-waiting-worker-disabled", 1126),
];

/// Dumps compared after the first differing one, unless `BROODLING_ALL` is set.
const AFTER_FIRST_DIFF: usize = 2;

/// One unit's order state in the game and the engine (`BROODLING_WATCH=<slot>`).
fn watch_unit(log: &mut String, game: &Game, snap: &Snapshot, slot: usize, frame: u32) {
    let Some(r) = snap.unit(slot) else {
        return;
    };
    let u = &game.units[broodling_core::list::Slot::new(slot)];
    let queue: Vec<u8> = game
        .order_queue(broodling_core::list::Slot::new(slot))
        .map(|o| o.order.0)
        .collect();
    say!(
        log,
        "    watch f{frame} game o{:02x}/{} t{} w{} {:?} q{:?} | engine o{:02x}/{} t{} w{} {:?} q{:?} pos {:?}",
        r.order,
        r.order_state,
        r.order_timer,
        r.order_wait,
        r.order_target,
        r.order_queue.len(),
        u.order.0,
        u.order_state,
        u.order_timer,
        u.order_wait,
        u.order_target,
        queue,
        u.flingy.position
    );
}

fn run(cap: &Capture, log: &mut String) -> Result<Option<Outcome>, String> {
    let opts = Options {
        early: false,
        after_first_diff: if std::env::var_os("BROODLING_ALL").is_some() {
            None
        } else {
            Some(AFTER_FIRST_DIFF)
        },
        until: std::env::var("BROODLING_UNTIL")
            .ok()
            .and_then(|s| s.parse().ok()),
        logic: None,
    };
    let watch: Option<usize> = std::env::var("BROODLING_WATCH")
        .ok()
        .and_then(|s| s.parse().ok());
    replay::run(cap, &opts, log, &mut |log, game, snap, frame| {
        if let Some(slot) = watch {
            watch_unit(log, game, snap, slot, frame);
        }
    })
}

#[test]
fn replays_equal_the_real_game_up_to_the_frontier() {
    let only = std::env::var("BROODLING_CAPTURE").ok();
    let mut caps = discover(&oracle_dir());
    caps.retain(|c| only.as_ref().is_none_or(|n| *n == c.name));
    // Weighted by the frame a run can reach: the longest replays start first.
    let results = common::par_map(
        &caps,
        |c| c.dump_names().last().map_or(0, |d| d.frame as usize),
        |c| {
            let mut log = String::new();
            let out = common::guarded(|| run(c, &mut log)).and_then(|r| r);
            (out, log)
        },
    );
    let mut unexpected = Vec::new();
    for (cap, (out, log)) in caps.iter().zip(results) {
        print!("{log}");
        let frontier = FRONTIERS.iter().find(|(n, _)| *n == cap.name);
        let out = match out {
            Ok(Some(out)) => out,
            Ok(None) => continue,
            Err(e) if frontier.is_some() => {
                unexpected.push(format!("{}: {e}", cap.name));
                continue;
            }
            Err(e) => {
                println!("{}: not enrolled, so not held to the test: {e}", cap.name);
                continue;
            }
        };
        if let Some(&(_, frontier)) = frontier {
            let reached = out.matched_through.unwrap_or(0);
            if reached < frontier {
                unexpected.push(format!(
                    "{}: matched only through frame {reached}, frontier {frontier}",
                    cap.name
                ));
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

/// Scenarios whose capture is named other than `scn-<scenario>`.
const SCENARIO_CAPTURES: &[(&str, &str)] = &[
    ("ai-abilities-p", "scn-ai-abilities-p2"),
    ("trigsplit-control", "scn-trigsplit-control-obj"),
    ("trigsplit-empty", "scn-trigsplit-empty-obj"),
    ("trigsplit-two", "scn-trigsplit-two-obj"),
];

/// `scenarios/digests.tsv` marks a scenario `verified` exactly when its capture has a frontier
/// here, and lists every scenario whose capture has one. Needs no capture and no maps.
#[test]
fn the_scenario_digests_mark_verified_the_scenarios_with_a_frontier() {
    let scenarios = common::repo().join("scenarios");
    let file = std::fs::read_to_string(scenarios.join("digests.tsv")).expect("the digests file");
    let capture_of = |name: &str| {
        SCENARIO_CAPTURES
            .iter()
            .find(|(s, _)| *s == name)
            .map_or_else(|| format!("scn-{name}"), |(_, c)| (*c).to_string())
    };
    // A capture taken on both clients has two rows.
    let frontiers: std::collections::BTreeSet<&str> = FRONTIERS
        .iter()
        .map(|(n, _)| n.trim_start_matches("x64/"))
        .collect();
    let mut wrong = Vec::new();
    let mut listed = Vec::new();
    let lines = file
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end);
    for line in lines.filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut fields = line.split('\t');
        let (name, mark) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
        listed.push(name);
        let capture = capture_of(name);
        match (mark, frontiers.contains(&capture.as_str())) {
            ("verified", true) | ("unverified", false) => {}
            ("verified", false) => wrong.push(format!("{name}: verified, but {capture} has none")),
            ("unverified", true) => {
                wrong.push(format!("{name}: unverified, but {capture} has one"))
            }
            _ => wrong.push(format!("{name}: marked `{mark}`")),
        }
    }
    for capture in &frontiers {
        let name = SCENARIO_CAPTURES
            .iter()
            .find(|(_, c)| c == capture)
            .map(|(s, _)| *s)
            .or_else(|| capture.strip_prefix("scn-"));
        let text = |n: &&str| scenarios.join(format!("{n}.txt")).is_file();
        if let Some(name) = name.filter(text).filter(|n| !listed.contains(n)) {
            wrong.push(format!("{name}: {capture} has a frontier, but no line"));
        }
    }
    assert!(
        wrong.is_empty(),
        "scenarios/digests.tsv against FRONTIERS:\n{}",
        wrong.join("\n")
    );
}
