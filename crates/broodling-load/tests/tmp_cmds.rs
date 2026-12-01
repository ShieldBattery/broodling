#[test]
fn print_commands() {
    let p = "../../assets/oracle/polestar-long/TvP-1v1-Pole_Star_1.1-1775940490.rep";
    let bytes = std::fs::read(p).unwrap();
    let mut l = broodling_load::game_setup_from_replay(&bytes).unwrap();
    for b in l.commands().unwrap() {
        if b.frame > 6000 {
            break;
        }
        for c in &b.commands {
            let s = format!("{:?}", c.command);
            if s.starts_with("Select") || s.starts_with("NoEffect") || s.starts_with("Hotkey") {
                continue;
            }
            println!("f{} p{} {}", b.frame, c.player, s);
        }
    }
}
