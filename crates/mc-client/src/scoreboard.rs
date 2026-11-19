//! `net.minecraft.scoreboard` on the client: the `Scoreboard` a
//! `WorldClient` holds. The server fills it with S3B–S3E
//! (`NetHandlerPlayClient.handleScoreboardObjective`, `handleUpdateScore`,
//! `handleDisplayScoreboard` and `handleTeams`, ported here as the
//! `handle_*` methods); the tab list and CheatBreaker's Scoreboard mod read
//! it.
//!
//! CheatBreaker's `Scoreboard` is not quite vanilla's:
//! - `addScoreObjective` takes any name, even a taken one: the new
//!   objective gets the name and the old one stays wherever it is shown or
//!   scored.
//! - `func_96519_k`, which removes an objective, asks
//!   `scoreObjectives.containsValue(name)` (a name among objectives, never
//!   true), so the name keeps pointing at the removed objective. It still
//!   clears the objective's display slots and drops its scores, but leaves
//!   each player's (possibly empty) score map in place.
//! - `func_96515_c` (an S3C removal) drops all of a player's scores.
//!
//! Objectives are Java objects compared by identity, so they live in an
//! arena and are named by [`ObjectiveId`]. `field_96544_c`, the score maps
//! by player, is a `HashMap`: its iteration order decides how equal scores
//! sort ([`Scoreboard::sorted_scores`]), so the players are kept in
//! insertion order with the most the map has held, which together give
//! Java 8's order (by bucket, then insertion). A bucket of nine names or
//! more would turn into a tree in Java; that is not modelled.
//!
//! The criteria lists (`scoreObjectiveCriterias`) only matter to the
//! server, and every objective the client makes is a dummy one, so they
//! are left out.

use mc_item::{java_hash_bucket, java_hash_capacity, java_string_hash};
use std::collections::HashMap;

/// A `ScoreObjective`, by identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectiveId(usize);

/// `ScoreObjective`: the client's are all `IScoreObjectiveCriteria.field_96641_b`
/// (dummy).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreObjective {
    /// `getName`
    pub name: String,
    /// `getDisplayName`
    pub display_name: String,
}

/// `ScorePlayerTeam`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScorePlayerTeam {
    /// `getRegisteredName`
    pub name: String,
    /// `func_96669_c` (`teamNameSPT`): the display name.
    pub display_name: String,
    /// `getColorPrefix`
    pub prefix: String,
    /// `getColorSuffix`
    pub suffix: String,
    /// `getAllowFriendlyFire`
    pub allow_friendly_fire: bool,
    /// `func_98297_h` (`canSeeFriendlyInvisibles`)
    pub see_friendly_invisibles: bool,
    /// `membershipSet`
    pub members: Vec<String>,
}

impl ScorePlayerTeam {
    /// `new ScorePlayerTeam(scoreboard, name)`.
    fn new(name: &str) -> Self {
        ScorePlayerTeam {
            name: name.to_string(),
            display_name: name.to_string(),
            prefix: String::new(),
            suffix: String::new(),
            allow_friendly_fire: true,
            see_friendly_invisibles: true,
            members: Vec::new(),
        }
    }

    /// `func_142053_d`: the name between the prefix and the suffix.
    pub fn format(&self, name: &str) -> String {
        format!("{}{name}{}", self.prefix, self.suffix)
    }

    /// `func_98299_i`: friendly fire (1) and seeing invisible teammates
    /// (2).
    pub fn friendly_flags(&self) -> i32 {
        i32::from(self.allow_friendly_fire) | i32::from(self.see_friendly_invisibles) << 1
    }

    /// `func_98298_a`
    pub fn set_friendly_flags(&mut self, flags: i32) {
        self.allow_friendly_fire = flags & 1 > 0;
        self.see_friendly_invisibles = flags & 2 > 0;
    }
}

/// `ScorePlayerTeam.formatPlayerName`: the name in its team's prefix and
/// suffix, or alone.
pub fn format_player_name(team: Option<&ScorePlayerTeam>, name: &str) -> String {
    match team {
        Some(t) => t.format(name),
        None => name.to_string(),
    }
}

/// What a packet handler threw in Java, which would end the game with a
/// crash report. The port stops the handler there instead, keeping what
/// it changed before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JavaException {
    NullPointer,
    IllegalArgument(String),
    IllegalState(String),
    ArrayIndexOutOfBounds(i32),
}

impl std::fmt::Display for JavaException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JavaException::NullPointer => write!(f, "java.lang.NullPointerException"),
            JavaException::IllegalArgument(m) => {
                write!(f, "java.lang.IllegalArgumentException: {m}")
            }
            JavaException::IllegalState(m) => write!(f, "java.lang.IllegalStateException: {m}"),
            JavaException::ArrayIndexOutOfBounds(i) => {
                write!(f, "java.lang.ArrayIndexOutOfBoundsException: {i}")
            }
        }
    }
}

/// One entry of `field_96544_c`: a player's scores by objective (the
/// `null` objective included, which an S3C for an unknown objective
/// scores).
#[derive(Debug, Clone)]
struct PlayerScores {
    name: String,
    scores: Vec<(Option<ObjectiveId>, i32)>,
}

/// `Scoreboard`.
#[derive(Debug, Clone, Default)]
pub struct Scoreboard {
    /// Every objective made, by [`ObjectiveId`].
    objectives: Vec<ScoreObjective>,
    /// `scoreObjectives`: objective names.
    by_name: HashMap<String, ObjectiveId>,
    /// `field_96544_c` in insertion order.
    players: Vec<PlayerScores>,
    /// The most entries `field_96544_c` has held, which sized its table.
    most_players: usize,
    /// `field_96541_d`: list, sidebar, below name.
    slots: [Option<ObjectiveId>; 3],
    /// `teams`
    teams: HashMap<String, ScorePlayerTeam>,
    /// `teamMemberships`: each player's team, by registered name.
    memberships: HashMap<String, String>,
}

impl Scoreboard {
    /// The objective `id` names.
    pub fn objective(&self, id: ObjectiveId) -> &ScoreObjective {
        &self.objectives[id.0]
    }

    /// `getObjective`
    pub fn get_objective(&self, name: &str) -> Option<ObjectiveId> {
        self.by_name.get(name).copied()
    }

    /// `new ScoreObjective(this, name, criteria)`: an objective of this
    /// board that no name leads to (CheatBreaker's preview makes one).
    pub fn new_objective(&mut self, name: &str) -> ObjectiveId {
        self.objectives.push(ScoreObjective {
            name: name.to_string(),
            display_name: name.to_string(),
        });
        ObjectiveId(self.objectives.len() - 1)
    }

    /// `addScoreObjective`: a new objective under `name`, whether or not
    /// the name was taken.
    pub fn add_objective(&mut self, name: &str) -> ObjectiveId {
        let id = self.new_objective(name);
        self.by_name.insert(name.to_string(), id);
        id
    }

    /// `ScoreObjective.setDisplayName`
    pub fn set_display_name(&mut self, id: ObjectiveId, display_name: &str) {
        self.objectives[id.0].display_name = display_name.to_string();
    }

    /// `func_96529_a`: `player`'s score for `objective`, made (at 0) if it
    /// has none.
    pub fn score_mut(&mut self, player: &str, objective: Option<ObjectiveId>) -> &mut i32 {
        let i = match self.players.iter().position(|p| p.name == player) {
            Some(i) => i,
            None => {
                self.players.push(PlayerScores {
                    name: player.to_string(),
                    scores: Vec::new(),
                });
                self.most_players = self.most_players.max(self.players.len());
                self.players.len() - 1
            }
        };
        let scores = &mut self.players[i].scores;
        let j = match scores.iter().position(|(o, _)| *o == objective) {
            Some(j) => j,
            None => {
                scores.push((objective, 0));
                scores.len() - 1
            }
        };
        &mut scores[j].1
    }

    /// `player`'s score for `objective`, if it has one.
    pub fn score(&self, player: &str, objective: ObjectiveId) -> Option<i32> {
        self.players
            .iter()
            .find(|p| p.name == player)?
            .scores
            .iter()
            .find(|(o, _)| *o == Some(objective))
            .map(|&(_, points)| points)
    }

    /// The players of `field_96544_c` in the order Java's `HashMap`
    /// iterates them: by bucket of a table sized for the most it has held,
    /// then by insertion.
    fn players_in_hash_order(&self) -> Vec<&PlayerScores> {
        let capacity = java_hash_capacity(self.most_players);
        let mut players: Vec<&PlayerScores> = self.players.iter().collect();
        players.sort_by_key(|p| java_hash_bucket(java_string_hash(&p.name), capacity));
        players
    }

    /// `getObjectiveNames`: the players with scores, in the map's order.
    pub fn player_names(&self) -> Vec<&str> {
        self.players_in_hash_order()
            .into_iter()
            .map(|p| p.name.as_str())
            .collect()
    }

    /// `func_96534_i`: the scores for `objective` as (player, points),
    /// lowest first (`Collections.sort` with `Score.field_96658_a`, which
    /// keeps equal scores in the map's order).
    pub fn sorted_scores(&self, objective: ObjectiveId) -> Vec<(String, i32)> {
        let mut out: Vec<(String, i32)> = self
            .players_in_hash_order()
            .into_iter()
            .filter_map(|p| {
                p.scores
                    .iter()
                    .find(|(o, _)| *o == Some(objective))
                    .map(|&(_, points)| (p.name.clone(), points))
            })
            .collect();
        out.sort_by_key(|&(_, points)| points);
        out
    }

    /// `func_96515_c(String)`: all of `player`'s scores.
    pub fn remove_player(&mut self, player: &str) {
        self.players.retain(|p| p.name != player);
    }

    /// `func_96519_k`: off the display slots and out of every player's
    /// scores. Its name still leads to it (see the module docs).
    pub fn remove_objective(&mut self, objective: Option<ObjectiveId>) {
        let Some(id) = objective else {
            return;
        };
        for slot in &mut self.slots {
            if *slot == Some(id) {
                *slot = None;
            }
        }
        for p in &mut self.players {
            p.scores.retain(|(o, _)| *o != Some(id));
        }
    }

    /// `func_96530_a`: show `objective` in display slot `slot`.
    pub fn set_display_slot(
        &mut self,
        slot: i32,
        objective: Option<ObjectiveId>,
    ) -> Result<(), JavaException> {
        let s = usize::try_from(slot)
            .ok()
            .and_then(|s| self.slots.get_mut(s))
            .ok_or(JavaException::ArrayIndexOutOfBounds(slot))?;
        *s = objective;
        Ok(())
    }

    /// `func_96539_a`: the objective shown in display slot `slot` (0 list,
    /// 1 sidebar, 2 below name).
    pub fn display_slot(&self, slot: usize) -> Option<ObjectiveId> {
        self.slots.get(slot).copied().flatten()
    }

    /// `getTeam`
    pub fn team(&self, name: &str) -> Option<&ScorePlayerTeam> {
        self.teams.get(name)
    }

    /// `createTeam`
    pub fn create_team(&mut self, name: &str) -> Result<(), JavaException> {
        if self.teams.contains_key(name) {
            return Err(JavaException::IllegalArgument(format!(
                "A team with the name '{name}' already exists!"
            )));
        }
        self.teams
            .insert(name.to_string(), ScorePlayerTeam::new(name));
        Ok(())
    }

    /// `removeTeam`: the team and its members' memberships.
    pub fn remove_team(&mut self, name: &str) {
        if let Some(team) = self.teams.remove(name) {
            for member in &team.members {
                self.memberships.remove(member);
            }
        }
    }

    /// `getPlayersTeam`
    pub fn players_team(&self, player: &str) -> Option<&ScorePlayerTeam> {
        self.teams.get(self.memberships.get(player)?)
    }

    /// `ScorePlayerTeam.formatPlayerName(getPlayersTeam(player), player)`.
    pub fn format_player_name(&self, player: &str) -> String {
        format_player_name(self.players_team(player), player)
    }

    /// `func_151392_a`: `player` joins team `team` (leaving their own), if
    /// there is such a team.
    pub fn add_player_to_team(&mut self, player: &str, team: &str) -> bool {
        if !self.teams.contains_key(team) {
            return false;
        }
        self.leave_team(player);
        self.memberships
            .insert(player.to_string(), team.to_string());
        let members = &mut self.teams.get_mut(team).expect("checked").members;
        if !members.iter().any(|m| m == player) {
            members.push(player.to_string());
        }
        true
    }

    /// `func_96524_g`: `player` leaves their team, if they have one.
    pub fn leave_team(&mut self, player: &str) -> bool {
        match self.memberships.get(player).cloned() {
            Some(team) => self.remove_player_from_team(player, Some(&team)).is_ok(),
            None => false,
        }
    }

    /// `removePlayerFromTeam`: throws unless `player` is on `team` (a
    /// team of this board, or Java's `null`).
    pub fn remove_player_from_team(
        &mut self,
        player: &str,
        team: Option<&str>,
    ) -> Result<(), JavaException> {
        let current = self.memberships.get(player).map(String::as_str);
        let Some(team) = team else {
            // `getPlayersTeam(player) != null` builds its message from the
            // null team; otherwise the null team's members are asked for.
            return Err(JavaException::NullPointer);
        };
        if current != Some(team) {
            return Err(JavaException::IllegalState(format!(
                "Player is either on another team or not on any team. Cannot remove from team '{team}'."
            )));
        }
        self.memberships.remove(player);
        if let Some(t) = self.teams.get_mut(team) {
            t.members.retain(|m| m != player);
        }
        Ok(())
    }

    /// `handleScoreboardObjective` (S3B): 0 adds an objective, 1 removes
    /// the one the name leads to, 2 renames it.
    pub fn handle_objective(
        &mut self,
        name: &str,
        display_name: &str,
        action: i8,
    ) -> Result<(), JavaException> {
        if action == 0 {
            let id = self.add_objective(name);
            self.set_display_name(id, display_name);
        } else {
            let objective = self.get_objective(name);
            if action == 1 {
                self.remove_objective(objective);
            } else if action == 2 {
                let id = objective.ok_or(JavaException::NullPointer)?;
                self.set_display_name(id, display_name);
            }
        }
        Ok(())
    }

    /// `handleUpdateScore` (S3C): 0 sets `player`'s score for the
    /// objective named (or for Java's `null`, when no objective has the
    /// name); 1 drops all of the player's scores.
    pub fn handle_score(&mut self, player: &str, action: i8, objective: &str, value: i32) {
        let objective = self.get_objective(objective);
        if action == 0 {
            *self.score_mut(player, objective) = value;
        } else if action == 1 {
            self.remove_player(player);
        }
    }

    /// `handleDisplayScoreboard` (S3D): an empty name clears the slot; a
    /// name no objective has clears it too.
    pub fn handle_display(&mut self, position: i8, objective: &str) -> Result<(), JavaException> {
        let objective = if objective.is_empty() {
            None
        } else {
            self.get_objective(objective)
        };
        self.set_display_slot(i32::from(position), objective)
    }

    /// `handleTeams` (S3E): mode 0 creates the team, 1 removes it, 2
    /// updates it, 3 adds players and 4 removes them; 0 also does what 2
    /// and 3 do.
    #[allow(clippy::too_many_arguments)] // the packet's fields
    pub fn handle_team(
        &mut self,
        name: &str,
        mode: i8,
        display_name: &str,
        prefix: &str,
        suffix: &str,
        friendly_flags: i8,
        players: &[String],
    ) -> Result<(), JavaException> {
        if mode == 0 {
            self.create_team(name)?;
        }
        let exists = self.teams.contains_key(name);
        if mode == 0 || mode == 2 {
            let team = self.teams.get_mut(name).ok_or(JavaException::NullPointer)?;
            team.display_name = display_name.to_string();
            team.prefix = prefix.to_string();
            team.suffix = suffix.to_string();
            team.set_friendly_flags(i32::from(friendly_flags));
        }
        if mode == 0 || mode == 3 {
            for p in players {
                self.add_player_to_team(p, name);
            }
        }
        if mode == 4 {
            for p in players {
                self.remove_player_from_team(p, exists.then_some(name))?;
            }
        }
        if mode == 1 {
            if !exists {
                return Err(JavaException::NullPointer);
            }
            self.remove_team(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[(String, i32)]) -> Vec<(&str, i32)> {
        v.iter().map(|(n, p)| (n.as_str(), *p)).collect()
    }

    #[test]
    fn scores_sort_lowest_first_and_ties_keep_the_hash_order() {
        let mut b = Scoreboard::default();
        let kills = b.add_objective("kills");
        // Buckets of 16: Steve 4, Alex 1, Notch 7, jeb_ 9.
        for (p, v) in [("Notch", 5), ("jeb_", 3), ("Steve", 3), ("Alex", 9)] {
            *b.score_mut(p, Some(kills)) = v;
        }
        assert_eq!(
            names(&b.sorted_scores(kills)),
            [("Steve", 3), ("jeb_", 3), ("Notch", 5), ("Alex", 9)]
        );
        // Equal scores: "Alex" (bucket 1) comes before "Steve" (bucket 4)
        // whichever went in first, as in CheatBreaker's preview.
        let mut preview = Scoreboard::default();
        let o = preview.new_objective("CheatBreaker");
        preview.score_mut("Steve", Some(o));
        preview.score_mut("Alex", Some(o));
        assert_eq!(
            names(&preview.sorted_scores(o)),
            [("Alex", 0), ("Steve", 0)]
        );
    }

    #[test]
    fn the_hash_order_follows_the_tables_growth_and_never_shrinks() {
        let mut b = Scoreboard::default();
        let o = b.add_objective("o");
        for p in ["Herobrine", "Dinnerbone", "Steve", "Alex"] {
            b.score_mut(p, Some(o));
        }
        // 16 buckets: Alex 1, Steve 4, Herobrine 6 then Dinnerbone 6.
        assert_eq!(
            b.player_names(),
            ["Alex", "Steve", "Herobrine", "Dinnerbone"]
        );
        // The 13th entry grows the table to 32: Steve moves to 20 and
        // Herobrine to 22.
        let extra: Vec<String> = (1..=10).map(|i| format!("P{i}")).collect();
        for p in &extra {
            b.score_mut(p, Some(o));
        }
        assert_eq!(
            b.player_names(),
            [
                "Alex",
                "P1",
                "P2",
                "P3",
                "P4",
                "P5",
                "Dinnerbone",
                "P6",
                "P7",
                "P8",
                "P9",
                "P10",
                "Steve",
                "Herobrine"
            ]
        );
        for p in &extra {
            b.remove_player(p);
        }
        assert_eq!(
            b.player_names(),
            ["Alex", "Dinnerbone", "Steve", "Herobrine"]
        );
        // A player who leaves and comes back goes to the end of their
        // bucket.
        b.remove_player("Alex");
        b.score_mut("P1", None);
        b.score_mut("Alex", Some(o));
        assert_eq!(
            b.player_names(),
            ["P1", "Alex", "Dinnerbone", "Steve", "Herobrine"]
        );
    }

    #[test]
    fn objectives_are_taken_over_and_never_lose_their_name() {
        let mut b = Scoreboard::default();
        b.handle_objective("kills", "Kills", 0).unwrap();
        let first = b.get_objective("kills").unwrap();
        b.handle_display(1, "kills").unwrap();
        b.handle_score("Notch", 0, "kills", 4);
        // A second "kills": the name leads to the new one, the sidebar
        // still shows the old one with its score.
        b.handle_objective("kills", "Kills 2", 0).unwrap();
        let second = b.get_objective("kills").unwrap();
        assert_ne!(first, second);
        assert_eq!(b.display_slot(1), Some(first));
        assert_eq!(b.objective(first).display_name, "Kills");
        assert_eq!(b.score("Notch", first), Some(4));
        assert_eq!(b.score("Notch", second), None);
        // Removing it clears its slots and scores, but "kills" still
        // names it: a rename or a score reaches the removed objective.
        b.handle_display(0, "kills").unwrap();
        b.handle_score("Notch", 0, "kills", 7);
        b.handle_score("Alex", 0, "kills", 2);
        b.handle_objective("kills", "", 1).unwrap();
        assert_eq!(b.display_slot(0), None);
        assert_eq!(b.display_slot(1), Some(first));
        assert_eq!(b.score("Notch", second), None);
        assert_eq!(b.score("Notch", first), Some(4));
        assert_eq!(b.score("Alex", second), None);
        // Alex's score map is empty but stays.
        assert_eq!(b.player_names(), ["Alex", "Notch"]);
        assert_eq!(b.get_objective("kills"), Some(second));
        b.handle_objective("kills", "Renamed", 2).unwrap();
        assert_eq!(b.objective(second).display_name, "Renamed");
        b.handle_score("jeb_", 0, "kills", 1);
        assert_eq!(names(&b.sorted_scores(second)), [("jeb_", 1)]);
        // Unknown names: removing is a no-op, renaming throws.
        assert_eq!(b.handle_objective("deaths", "", 1), Ok(()));
        assert_eq!(
            b.handle_objective("deaths", "Deaths", 2),
            Err(JavaException::NullPointer)
        );
        // Any other action does nothing.
        assert_eq!(b.handle_objective("kills", "Other", 3), Ok(()));
        assert_eq!(b.objective(second).display_name, "Renamed");
    }

    #[test]
    fn score_updates() {
        let mut b = Scoreboard::default();
        b.handle_objective("kills", "Kills", 0).unwrap();
        b.handle_objective("deaths", "Deaths", 0).unwrap();
        let (kills, deaths) = (
            b.get_objective("kills").unwrap(),
            b.get_objective("deaths").unwrap(),
        );
        b.handle_score("Notch", 0, "kills", 3);
        b.handle_score("Notch", 0, "deaths", 1);
        b.handle_score("Notch", 0, "kills", -2);
        assert_eq!(b.score("Notch", kills), Some(-2));
        // A score for no objective goes under Java's null key: it shows
        // nowhere but the player now has a score map.
        b.handle_score("Steve", 0, "nothing", 9);
        assert_eq!(b.player_names(), ["Steve", "Notch"]);
        assert!(b.sorted_scores(kills).iter().all(|(n, _)| n != "Steve"));
        // Removal drops every score of the player.
        b.handle_score("Notch", 1, "", 0);
        assert_eq!(b.score("Notch", kills), None);
        assert_eq!(b.score("Notch", deaths), None);
        assert_eq!(b.player_names(), ["Steve"]);
        // Other actions do nothing.
        b.handle_score("Alex", 2, "kills", 5);
        assert_eq!(b.player_names(), ["Steve"]);
    }

    #[test]
    fn display_slots() {
        let mut b = Scoreboard::default();
        b.handle_objective("kills", "Kills", 0).unwrap();
        let kills = b.get_objective("kills");
        b.handle_display(0, "kills").unwrap();
        b.handle_display(2, "kills").unwrap();
        assert_eq!(b.display_slot(0), kills);
        assert_eq!(b.display_slot(2), kills);
        // An unknown name clears the slot, as does an empty one.
        b.handle_display(0, "deaths").unwrap();
        assert_eq!(b.display_slot(0), None);
        b.handle_display(2, "").unwrap();
        assert_eq!(b.display_slot(2), None);
        // field_96541_d has three slots.
        assert_eq!(
            b.handle_display(3, "kills"),
            Err(JavaException::ArrayIndexOutOfBounds(3))
        );
        assert_eq!(
            b.handle_display(-1, ""),
            Err(JavaException::ArrayIndexOutOfBounds(-1))
        );
        assert_eq!(b.display_slot(3), None);
    }

    fn team_packet(
        b: &mut Scoreboard,
        mode: i8,
        prefix: &str,
        players: &[&str],
    ) -> Result<(), JavaException> {
        let players: Vec<String> = players.iter().map(|p| p.to_string()).collect();
        b.handle_team("red", mode, "Red Team", prefix, "§r", 2, &players)
    }

    #[test]
    fn teams_prefix_their_members() {
        let mut b = Scoreboard::default();
        team_packet(&mut b, 0, "§c", &["Notch", "jeb_"]).unwrap();
        let red = b.team("red").unwrap();
        assert_eq!(red.display_name, "Red Team");
        assert_eq!(
            (red.allow_friendly_fire, red.see_friendly_invisibles),
            (false, true)
        );
        assert_eq!(red.friendly_flags(), 2);
        assert_eq!(b.format_player_name("Notch"), "§cNotch§r");
        assert_eq!(b.format_player_name("Steve"), "Steve");
        // Creating it again throws before changing anything.
        assert_eq!(
            team_packet(&mut b, 0, "§9", &["Steve"]),
            Err(JavaException::IllegalArgument(
                "A team with the name 'red' already exists!".into()
            ))
        );
        assert_eq!(b.format_player_name("Steve"), "Steve");
        // An update changes the look, not the members.
        team_packet(&mut b, 2, "§9", &[]).unwrap();
        assert_eq!(b.format_player_name("jeb_"), "§9jeb_§r");
        // Joining another team leaves the first.
        b.handle_team("blue", 0, "Blue", "§1", "", 3, &[]).unwrap();
        b.handle_team("blue", 3, "", "", "", 0, &["jeb_".into()])
            .unwrap();
        assert_eq!(b.players_team("jeb_").unwrap().name, "blue");
        assert_eq!(b.team("red").unwrap().members, ["Notch"]);
        // Adding to a team that does not exist does nothing.
        b.handle_team("green", 3, "", "", "", 0, &["Steve".into()])
            .unwrap();
        assert!(b.players_team("Steve").is_none());
        // Removing players stops at the first one not on the team, after
        // removing the ones before it.
        team_packet(&mut b, 3, "", &["Steve", "Alex"]).unwrap();
        assert_eq!(
            team_packet(&mut b, 4, "", &["Notch", "jeb_", "Steve"]),
            Err(JavaException::IllegalState(
                "Player is either on another team or not on any team. Cannot remove from team 'red'."
                    .into()
            ))
        );
        assert!(b.players_team("Notch").is_none());
        assert_eq!(b.players_team("Steve").unwrap().name, "red");
        // Removing the team frees its members.
        team_packet(&mut b, 1, "", &[]).unwrap();
        assert!(b.team("red").is_none());
        assert!(b.players_team("Steve").is_none());
        assert_eq!(b.players_team("jeb_").unwrap().name, "blue");
    }

    #[test]
    fn a_missing_team_throws_where_java_dereferences_it() {
        let mut b = Scoreboard::default();
        assert_eq!(
            team_packet(&mut b, 2, "§c", &[]),
            Err(JavaException::NullPointer)
        );
        assert_eq!(
            team_packet(&mut b, 1, "", &[]),
            Err(JavaException::NullPointer)
        );
        assert_eq!(
            team_packet(&mut b, 4, "", &["Notch"]),
            Err(JavaException::NullPointer)
        );
        // With no names to remove nothing is dereferenced.
        assert_eq!(team_packet(&mut b, 4, "", &[]), Ok(()));
        // An unknown mode does nothing.
        assert_eq!(team_packet(&mut b, 7, "", &["Notch"]), Ok(()));
        assert!(b.team("red").is_none());
    }
}
