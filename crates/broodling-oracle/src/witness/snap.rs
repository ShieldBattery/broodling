//! Everything the checks need from one dump, read once.

use crate::dump::Dump;
use crate::error::DumpError;
use crate::view::{Links, ListHeads, PLAYER_LISTS, StateView, UnitRecord};

/// One state dump's unit lists, slot records and kernel globals.
#[derive(Debug)]
pub struct Snap {
    pub label: String,
    pub step: u32,
    /// `sim_frame` from the csv metadata.
    pub meta_frame: u32,
    pub boundary: String,
    pub capacity: usize,
    pub unit_count: u32,
    /// The frame counter read from the bytes of the `game` object.
    pub game_frame: u32,
    pub seed: u32,
    pub order_timer: u32,
    pub secondary_timer: u32,
    pub vision: u32,
    pub heads: ListHeads,
    pub last_active: Option<usize>,
    pub active: Vec<usize>,
    pub hidden: Vec<usize>,
    pub dying: Vec<usize>,
    pub revealer: Vec<usize>,
    pub free: Vec<usize>,
    /// One walked list per player.
    pub players: Vec<Vec<usize>>,
    pub units: Vec<UnitRecord>,
}

impl Snap {
    pub fn read(label: &str, dump: &Dump) -> Result<Self, DumpError> {
        let view = StateView::new(dump)?;
        let heads = view.heads()?;
        let walk = |head, what| view.walk(head, Links::Main, what);
        let mut players = Vec::with_capacity(PLAYER_LISTS);
        for (i, head) in heads.player.iter().enumerate() {
            players.push(view.walk(*head, Links::Player, &format!("player {i} list"))?);
        }
        let units = (0..view.capacity())
            .map(|s| view.unit(s))
            .collect::<Result<Vec<_>, _>>()?;
        let meta = dump.meta();
        Ok(Self {
            label: label.to_string(),
            step: meta.step_index,
            meta_frame: meta.sim_frame,
            boundary: meta.boundary.clone(),
            capacity: view.capacity(),
            unit_count: view.unit_count()?,
            game_frame: view.frame_counter()?,
            seed: view.rng_seed()?,
            order_timer: view.order_timer_reset()?,
            secondary_timer: view.secondary_order_timer_reset()?,
            vision: view.vision_update_counter()?,
            last_active: view.last_active()?,
            active: walk(heads.active, "active list")?,
            hidden: walk(heads.hidden, "hidden list")?,
            dying: walk(heads.dying, "dying list")?,
            revealer: walk(heads.revealer, "revealer list")?,
            free: walk(heads.free, "free list")?,
            heads,
            players,
            units,
        })
    }

    /// For each slot, whether it is on the free list.
    pub fn on_free_list(&self) -> Vec<bool> {
        let mut flags = vec![false; self.capacity];
        for &s in &self.free {
            flags[s] = true;
        }
        flags
    }

    /// Slots not on the free list, ascending.
    pub fn in_use(&self) -> Vec<usize> {
        let free = self.on_free_list();
        (0..self.capacity).filter(|&s| !free[s]).collect()
    }

    /// The four lists a live unit sits on, with their names.
    pub fn main_lists(&self) -> [(&'static str, &[usize]); 4] {
        [
            ("active", &self.active),
            ("hidden", &self.hidden),
            ("dying", &self.dying),
            ("revealer", &self.revealer),
        ]
    }

    /// True for the dump taken before the first object step.
    pub fn is_init(&self) -> bool {
        self.step == 0 && self.boundary == "init"
    }
}
