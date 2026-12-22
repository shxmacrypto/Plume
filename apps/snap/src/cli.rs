//! What a launch asks for: from the command line, a shortcut, the icon near the clock or the window itself.
//!
//! The same words travel from a second launch to the running Plume Snap ([`Ask::parse`] reads them there again: only
//! these are understood, anything else opens the window).

/// What the person points at to capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Area,
    Window,
    Screen,
    /// Every screen in one picture.
    All,
}

/// What is done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Picture,
    /// Its text is read and copied.
    Text,
    /// The colour under the pointer is copied.
    Color,
    /// It is recorded.
    Record,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The window.
    Open,
    /// The window, on one of its pages ("history", "record", "settings").
    Page(String),
    /// Choose on the screen (a whole screen or all of them: at once), after `delay` seconds.
    Capture {
        goal: Goal,
        pick: Pick,
        delay: Option<u32>,
    },
    /// The area of last time, at once.
    Again {
        delay: Option<u32>,
    },
    /// Ends the recording.
    Stop,
    /// A picture of the disk, to mark up or to pin.
    Edit(String),
    Pin(String),
    /// Near the clock only.
    Background,
    Quit,
}

pub const DELAYS: [u32; 4] = [0, 3, 5, 10];

fn file_after(args: &[String], i: usize) -> Option<String> {
    args.get(i + 1).filter(|a| !a.starts_with('-') && !a.is_empty()).cloned()
}

impl Ask {
    pub fn parse(args: &[String]) -> Ask {
        let low: Vec<String> = args.iter().map(|a| a.to_lowercase()).collect();
        let at = |name: &str| low.iter().position(|a| a == name);
        let delay = at("--delay").and_then(|i| low.get(i + 1)).and_then(|n| n.parse::<u32>().ok()).map(|n| n.min(60));
        for (name, make) in [("--edit", Ask::Edit as fn(String) -> Ask), ("--pin", Ask::Pin)] {
            if let Some(f) = at(name).and_then(|i| file_after(args, i)) {
                return make(f);
            }
        }
        if at("--quit").is_some() {
            return Ask::Quit;
        }
        if at("--stop").is_some() {
            return Ask::Stop;
        }
        let pick = [("--area", Pick::Area), ("--window", Pick::Window), ("--screen", Pick::Screen), ("--all", Pick::All)]
            .into_iter()
            .find(|(n, _)| at(n).is_some())
            .map(|(_, p)| p);
        let goal = [("--record", Goal::Record), ("--text", Goal::Text), ("--color", Goal::Color)].into_iter().find(|(n, _)| at(n).is_some()).map(|(_, g)| g);
        if goal.is_some() || pick.is_some() {
            let goal = goal.unwrap_or(Goal::Picture);
            let pick = pick.unwrap_or(Pick::Area);
            // (several screens cannot be recorded at once: the area is chosen)
            let pick = if goal == Goal::Record && pick == Pick::All { Pick::Screen } else { pick };
            return Ask::Capture { goal, pick, delay };
        }
        if at("--again").is_some() {
            return Ask::Again { delay };
        }
        if at("--background").is_some() {
            return Ask::Background;
        }
        for page in ["history", "record", "settings"] {
            if at(&format!("--page={page}")).is_some() || (page != "record" && at(&format!("--{page}")).is_some()) {
                return Ask::Page(page.into());
            }
        }
        // a picture alone: to mark it up
        if let Some(f) = args.first().filter(|a| !a.starts_with('-') && std::path::Path::new(a).is_file()) {
            return Ask::Edit(f.clone());
        }
        Ask::Open
    }
}

/// The arguments for the running Plume Snap: one per line. A relative path means something only here.
pub fn to_text(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if !a.starts_with('-') && std::path::Path::new(a).is_file() {
                std::path::absolute(a).map_or(a.clone(), |p| p.display().to_string())
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn from_text(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(line: &str) -> Ask {
        Ask::parse(&line.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn command_line() {
        let cap = |goal, pick, delay| Ask::Capture { goal, pick, delay };
        assert_eq!(ask(""), Ask::Open);
        assert_eq!(ask("--area"), cap(Goal::Picture, Pick::Area, None));
        assert_eq!(ask("--window --delay 5"), cap(Goal::Picture, Pick::Window, Some(5)));
        assert_eq!(ask("--SCREEN"), cap(Goal::Picture, Pick::Screen, None));
        assert_eq!(ask("--all --delay 9999"), cap(Goal::Picture, Pick::All, Some(60)));
        assert_eq!(ask("--text"), cap(Goal::Text, Pick::Area, None));
        assert_eq!(ask("--color"), cap(Goal::Color, Pick::Area, None));
        assert_eq!(ask("--record --window"), cap(Goal::Record, Pick::Window, None));
        assert_eq!(ask("--record --all"), cap(Goal::Record, Pick::Screen, None));
        assert_eq!(ask("--again --delay x"), Ask::Again { delay: None });
        assert_eq!(ask("--stop"), Ask::Stop);
        assert_eq!(ask("--background"), Ask::Background);
        assert_eq!(ask("--history"), Ask::Page("history".into()));
        assert_eq!(ask("--page=record"), Ask::Page("record".into()));
        assert_eq!(ask("--edit"), Ask::Open);
        assert_eq!(ask("--edit C:\\a.png"), Ask::Edit("C:\\a.png".into()));
        assert_eq!(ask("--something"), Ask::Open);
    }

    #[test]
    fn through_the_running_one() {
        let args = vec!["--pin".to_string(), "C:\\My pictures\\a b.png".to_string()];
        assert_eq!(from_text(&to_text(&args)), args);
        assert_eq!(Ask::parse(&from_text("")), Ask::Open);
    }
}
