//! What the switches of the Tweaks page mean. A switch shows the PC as it will be after Apply: as it is now, until it
//! is pressed. Turning one on ticks the tweak; turning off one that Plume Boost turned on asks for its undo; a tweak
//! that was on before Plume Boost has nothing to be put back.

use crate::{
    engine::Status,
    tweaks::{TWEAKS, by_id},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Switches<'a> {
    /// In the order of TWEAKS.
    pub statuses: &'a [Status],
    pub ticked: Vec<&'static str>,
    /// Switched off again, waiting for Apply.
    pub offs: Vec<&'static str>,
    /// The tweaks with something to undo.
    pub ours: &'a [String],
}

impl Switches<'_> {
    fn status(&self, id: &str) -> Status {
        TWEAKS.iter().position(|t| t.id == id).and_then(|i| self.statuses.get(i)).copied().unwrap_or(Status::Unavailable)
    }

    fn is_ours(&self, id: &str) -> bool {
        self.ours.iter().any(|c| c == id)
    }

    /// The ticked tweaks that Apply would change (not already on, available).
    pub fn to_apply(&self) -> Vec<&'static str> {
        self.ticked.iter().copied().filter(|id| matches!(self.status(id), Status::Off | Status::Partly)).collect()
    }

    /// The tweaks Apply would put back as before Plume Boost.
    pub fn to_put_back(&self) -> Vec<&'static str> {
        self.offs.iter().copied().filter(|id| self.status(id) == Status::On && self.is_ours(id)).collect()
    }

    /// Whether TWEAKS[i] is on once Apply is pressed.
    pub fn will_be_on(&self, i: usize) -> bool {
        let t = &TWEAKS[i];
        match self.statuses.get(i) {
            Some(Status::On) => {
                // (another one of its group chosen instead: one power plan at a time)
                let replaced = t.group.is_some() && self.to_apply().iter().any(|o| *o != t.id && by_id(o).is_some_and(|o| o.group == t.group));
                !replaced && !self.to_put_back().contains(&t.id)
            }
            Some(Status::Off | Status::Partly) => self.ticked.contains(&t.id),
            _ => false,
        }
    }

    /// The switch of TWEAKS[i] is pressed. False: it was on before Plume Boost, so there is nothing to put back.
    pub fn press(&mut self, i: usize) -> bool {
        let t = &TWEAKS[i];
        let on_now = self.status(t.id) == Status::On;
        let same_group = |x: &str| t.group.is_some() && by_id(x).is_some_and(|o| o.group == t.group);
        if self.will_be_on(i) {
            if on_now && !self.is_ours(t.id) {
                return false;
            }
            self.ticked.retain(|x| *x != t.id);
            if on_now {
                self.offs.push(t.id);
            }
        } else {
            self.offs.retain(|x| *x != t.id && !same_group(x));
            self.ticked.retain(|x| *x != t.id && !same_group(x));
            self.ticked.push(t.id);
        }
        true
    }

    /// Every switch shows the PC as it is again.
    pub fn discard(&mut self) {
        let todo = self.to_apply();
        self.ticked.retain(|id| !todo.contains(id));
        self.offs.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: &str) -> usize {
        TWEAKS.iter().position(|t| t.id == id).unwrap()
    }

    fn pc(on: &[&str]) -> Vec<Status> {
        TWEAKS.iter().map(|t| if on.contains(&t.id) { Status::On } else { Status::Off }).collect()
    }

    #[test]
    fn a_switch_shows_the_pc_until_it_is_pressed() {
        let statuses = pc(&["plan_balanced", "game_mode"]);
        let mut s = Switches { statuses: &statuses, ticked: vec![], offs: vec![], ours: &[] };
        assert!(s.will_be_on(at("game_mode")) && !s.will_be_on(at("hags")));
        assert!(s.press(at("hags")));
        assert!(s.will_be_on(at("hags")));
        assert_eq!(s.to_apply(), ["hags"]);
        // pressed again: nothing waits any more
        assert!(s.press(at("hags")));
        assert!(s.to_apply().is_empty() && !s.will_be_on(at("hags")));
        // on before Plume Boost: nothing to put back
        assert!(!s.press(at("game_mode")));
        assert!(s.will_be_on(at("game_mode")) && s.to_put_back().is_empty());
    }

    #[test]
    fn one_power_plan_at_a_time() {
        let statuses = pc(&["plan_balanced"]);
        let mut s = Switches { statuses: &statuses, ticked: vec![], offs: vec![], ours: &[] };
        s.press(at("plan_high"));
        s.press(at("plan_ultimate"));
        assert_eq!(s.to_apply(), ["plan_ultimate"]);
        // the plan in use is shown off, since the other one replaces it; pressing it keeps it
        assert!(!s.will_be_on(at("plan_balanced")));
        assert!(s.press(at("plan_balanced")));
        assert!(s.to_apply().is_empty() && s.will_be_on(at("plan_balanced")));
    }

    #[test]
    fn a_tweak_plume_boost_turned_on_can_be_put_back() {
        let statuses = pc(&["hags", "plan_high"]);
        let ours = ["hags".to_string(), "plan_high".to_string()];
        let mut s = Switches { statuses: &statuses, ticked: vec!["hags", "plan_high"], offs: vec![], ours: &ours };
        assert!(s.press(at("hags")));
        assert_eq!((s.to_put_back(), s.will_be_on(at("hags"))), (vec!["hags"], false));
        assert!(s.press(at("hags")));
        assert!(s.to_put_back().is_empty() && s.will_be_on(at("hags")));
        // a plan put back, then another chosen instead: only the new one waits
        s.press(at("plan_high"));
        assert_eq!(s.to_put_back(), ["plan_high"]);
        s.press(at("plan_balanced"));
        assert!(s.to_put_back().is_empty());
        assert_eq!(s.to_apply(), ["plan_balanced"]);
        s.discard();
        assert!(s.to_apply().is_empty() && s.to_put_back().is_empty());
        // undone elsewhere meanwhile: it no longer waits
        let none = Switches { statuses: &statuses, ticked: vec![], offs: vec!["hags"], ours: &[] };
        assert!(none.to_put_back().is_empty());
    }
}
