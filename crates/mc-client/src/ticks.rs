//! `WorldServer`'s pending block updates — `NextTickListEntry`s in a
//! `TreeSet` (the order they run in) and a `HashSet` (one per position and
//! block) — and their place in a chunk's `TileTicks`.

use mc_nbt::NbtCompound;
use mc_world::Chunk;
use std::collections::{BTreeMap, HashSet};

/// `NextTickListEntry`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickEntry {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: u16,
    /// `scheduledTime`, in world total time.
    pub time: i64,
    pub priority: i32,
}

/// A pending update's position and block.
type BlockAt = (i32, i32, i32, u16);

/// The pending block updates of a world.
#[derive(Debug, Default)]
pub struct PendingTicks {
    /// `pendingTickListEntriesTreeSet`, in `NextTickListEntry.compareTo`
    /// order: due time, priority, then the order the entries were made.
    queue: BTreeMap<(i64, i32, u64), BlockAt>,
    /// `pendingTickListEntriesHashSet`: position and block.
    set: HashSet<BlockAt>,
    /// `NextTickListEntry.nextTickEntryID`
    next_id: u64,
}

/// `WorldServer.tickUpdates` runs at most this many entries a tick.
const MAX_PER_TICK: usize = 1000;

impl PendingTicks {
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Whether an update for this block at this position is pending.
    pub fn contains(&self, x: i32, y: i32, z: i32, block: u16) -> bool {
        self.set.contains(&(x, y, z, block))
    }

    /// Add an entry, unless one for the same position and block is
    /// pending (`pendingTickListEntriesHashSet.contains`).
    pub fn add(&mut self, x: i32, y: i32, z: i32, block: u16, time: i64, priority: i32) -> bool {
        if !self.set.insert((x, y, z, block)) {
            return false;
        }
        self.next_id += 1;
        self.queue
            .insert((time, priority, self.next_id), (x, y, z, block));
        true
    }

    /// The first part of `tickUpdates`: the entries due by `now`, at most
    /// 1000, in order, taken off the lists.
    pub fn take_due(&mut self, now: i64) -> Vec<TickEntry> {
        let mut out = Vec::new();
        while out.len() < MAX_PER_TICK {
            let Some((&key, &(x, y, z, block))) = self.queue.first_key_value() else {
                break;
            };
            if key.0 > now {
                break;
            }
            self.queue.remove(&key);
            self.set.remove(&(x, y, z, block));
            out.push(TickEntry {
                x,
                y,
                z,
                block,
                time: key.0,
                priority: key.1,
            });
        }
        out
    }

    /// `getPendingBlockUpdates(chunk, false)`: the entries from two blocks
    /// short of the chunk on x and z up to its far edges (vanilla's range
    /// reaches into the −x and −z neighbours), in order.
    pub fn in_chunk(&self, cx: i32, cz: i32) -> Vec<TickEntry> {
        let (x0, z0) = ((cx << 4) - 2, (cz << 4) - 2);
        let (x1, z1) = (x0 + 16 + 2, z0 + 16 + 2);
        self.queue
            .iter()
            .filter(|&(_, &(x, _, z, _))| x >= x0 && x < x1 && z >= z0 && z < z1)
            .map(|(&(time, priority, _), &(x, y, z, block))| TickEntry {
                x,
                y,
                z,
                block,
                time,
                priority,
            })
            .collect()
    }

    /// The `TileTicks` `AnvilChunkLoader.writeChunkToNBT` saves for a
    /// chunk: `t` is the delay left at `now`.
    pub fn tile_ticks(&self, cx: i32, cz: i32, now: i64) -> Vec<NbtCompound> {
        self.in_chunk(cx, cz)
            .into_iter()
            .map(|e| {
                let mut n = NbtCompound::new();
                n.put_int("i", e.block as i32);
                n.put_int("x", e.x);
                n.put_int("y", e.y);
                n.put_int("z", e.z);
                n.put_int("t", (e.time - now) as i32);
                n.put_int("p", e.priority);
                n
            })
            .collect()
    }

    /// `AnvilChunkLoader.loadEntities`: the chunk's `TileTicks` become
    /// pending updates (`WorldServer.func_147446_b`) and leave the chunk,
    /// which gets its pending updates back when it is saved.
    pub fn load_chunk(&mut self, chunk: &mut Chunk, now: i64) {
        for t in std::mem::take(&mut chunk.tile_ticks) {
            let int = |k: &str| t.get_int(k).unwrap_or(0);
            let block = int("i");
            // An air entry would never run (`tickUpdates` skips air).
            if !(1..=u16::MAX as i32).contains(&block) {
                continue;
            }
            self.add(
                int("x"),
                int("y"),
                int("z"),
                block as u16,
                now + int("t") as i64,
                int("p"),
            );
        }
    }

    /// Forget every entry (leaving the world).
    pub fn clear(&mut self) {
        self.queue.clear();
        self.set.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_run_by_due_time_then_priority_then_age_once_each() {
        let mut p = PendingTicks::default();
        assert!(p.add(0, 64, 0, 8, 15, 0));
        assert!(p.add(1, 64, 0, 8, 10, 0));
        assert!(p.add(2, 64, 0, 8, 10, -1));
        assert!(p.add(3, 64, 0, 8, 10, 0));
        // Same position and block: not added again.
        assert!(!p.add(1, 64, 0, 8, 5, 0));
        assert!(p.add(1, 64, 0, 9, 5, 0));
        let order: Vec<i32> = p.take_due(10).iter().map(|e| e.x).collect();
        assert_eq!(order, vec![1, 2, 1, 3]);
        assert_eq!(p.len(), 1);
        assert!(p.take_due(14).is_empty());
        assert_eq!(p.take_due(15).len(), 1);
        assert!(p.is_empty());
    }

    #[test]
    fn at_most_a_thousand_run_a_tick() {
        let mut p = PendingTicks::default();
        for x in 0..1500 {
            p.add(x, 64, 0, 8, 0, 0);
        }
        assert_eq!(p.take_due(0).len(), 1000);
        assert_eq!(p.take_due(0).len(), 500);
    }

    #[test]
    fn tile_ticks_round_trip_with_the_remaining_delay() {
        let mut p = PendingTicks::default();
        p.add(5, 70, 7, 8, 105, 0);
        // Two blocks into the −x neighbour count as this chunk's too.
        p.add(-2, 70, 7, 10, 130, 0);
        p.add(-3, 70, 7, 10, 130, 0);
        p.add(16, 70, 7, 10, 130, 0);
        let saved = p.tile_ticks(0, 0, 100);
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].get_int("x"), Some(5));
        assert_eq!(saved[0].get_int("t"), Some(5));
        assert_eq!(saved[1].get_int("x"), Some(-2));

        let mut chunk = Chunk::new(0, 0, true);
        chunk.tile_ticks = saved;
        let mut q = PendingTicks::default();
        q.load_chunk(&mut chunk, 1000);
        assert!(chunk.tile_ticks.is_empty());
        let due = q.take_due(1005);
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].x, due[0].block, due[0].time), (5, 8, 1005));
        assert!(q.contains(-2, 70, 7, 10));
    }
}
