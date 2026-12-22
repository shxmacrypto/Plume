//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Calendar's choice, otherwise the Suite's, otherwise Windows'). Dates and times are written the way each
//! language writes them.

use crate::date::Date;
use plume_ui::dates;
use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(false);

pub fn set(lang: &str) {
    let fr = match lang {
        "fr" => true,
        "en" => false,
        _ => system_french(),
    };
    // the other languages (plume-ui `lang`, the generated `i18n_more`): French then steps aside
    plume_ui::lang::choose(lang);
    FR.store(fr && plume_ui::lang::more().is_none(), Ordering::Relaxed);
}

pub fn french() -> bool {
    FR.load(Ordering::Relaxed)
}

fn system_french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

/// `{}` holes filled in order.
pub fn fill(s: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut i = 0;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        out.push_str(args.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

/// The language dates are written in: one of the translated languages, otherwise French or English.
fn lang() -> plume_ui::lang::Lang {
    dates::lang(french())
}

/// Dates written with numbers only ("3/4"): the day first, except in Japanese and Chinese (the month first) and in
/// English, where Windows' short date format decides (the United States write the month first).
pub fn day_first() -> bool {
    match lang() {
        plume_ui::lang::Lang::En => day_first_for(plume_ui::lang::Lang::En, &crate::settings::short_date_format()),
        l => day_first_for(l, ""),
    }
}

fn day_first_for(l: plume_ui::lang::Lang, short_date: &str) -> bool {
    use plume_ui::lang::Lang;
    match l {
        Lang::Ja | Lang::Zh => false,
        Lang::En => matches!((short_date.find('d'), short_date.find('M')), (Some(d), Some(m)) if d < m),
        _ => true,
    }
}

/// "Nov" / "nov.".
pub fn month_short(m: u32) -> String {
    dates::month_short(lang(), m).to_string()
}

/// "Wednesday" / "mercredi" (0 = Monday).
pub fn day(wd: u32) -> &'static str {
    dates::day(lang(), wd)
}

/// "Wed" / "mer.".
pub fn day_short(wd: u32) -> String {
    dates::day_short(lang(), wd).to_string()
}

/// "W" / "M" (the mini month's column heads).
pub fn day_letter(wd: u32) -> String {
    dates::day_letter(lang(), wd).to_string()
}

pub fn cap(s: &str) -> String {
    dates::cap(s)
}

/// "November 2026" / "Novembre 2026".
pub fn month_year(d: Date) -> String {
    dates::month_year(lang(), d.y as i64, d.m)
}

/// "Wednesday, November 11" / "Mercredi 11 novembre".
pub fn long_date(d: Date) -> String {
    cap(&dates::long_date(lang(), d.weekday(), d.d, d.m, None))
}

/// Like `long_date`, with the year.
pub fn long_date_year(d: Date) -> String {
    cap(&dates::long_date(lang(), d.weekday(), d.d, d.m, Some(d.y as i64)))
}

/// "Nov 11" / "11 nov.".
pub fn short_date(d: Date) -> String {
    dates::day_month_short(lang(), d.d, d.m)
}

/// The first day of a month in the month's grid: "1 Dec" / "1 déc." / "12月1日".
pub fn first_of_month(d: Date) -> String {
    match lang() {
        // (as it was written before the other languages)
        plume_ui::lang::Lang::En | plume_ui::lang::Lang::Fr => format!("{} {}", d.d, month_short(d.m)),
        l => dates::day_month_short(l, d.d, d.m),
    }
}

/// The days a week or an agenda shows: "November 9 – 15, 2026", "Nov 30 – Dec 6, 2026"…
pub fn span(a: Date, last: Date) -> String {
    let l = lang();
    if a.m == last.m && a.y == last.y {
        dates::days_of_month(l, a.d, last.d, a.m, a.y as i64)
    } else if a.y == last.y {
        dates::days_of_year(l, (a.d, a.m), (last.d, last.m), a.y as i64)
    } else {
        dates::days_of_years(l, (a.d, a.m, a.y as i64), (last.d, last.m, last.y as i64))
    }
}

/// "14:30", or "2:30 PM" / "2 PM" on a 12-hour clock.
pub fn time(secs: u32, h24: bool) -> String {
    let h = secs / 3600 % 24;
    let m = secs / 60 % 60;
    if h24 {
        return format!("{h:02}:{m:02}");
    }
    let (hh, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    if m == 0 { format!("{hh} {ap}") } else { format!("{hh}:{m:02} {ap}") }
}

/// A short hour label for the grid: "14:00" / "2 PM".
pub fn hour_label(h: u32, h24: bool) -> String {
    time(h * 3600, h24)
}

/// "10 minutes before", "1 hour before", "1 day before", "At the start".
pub fn reminder(before: i64) -> String {
    if before == 0 {
        return tr("At the start").into();
    }
    let (n, unit) = if before % 86_400 == 0 {
        (before / 86_400, if before == 86_400 { tr("day") } else { tr("days") })
    } else if before % 3600 == 0 {
        (before / 3600, if before == 3600 { tr("hour") } else { tr("hours") })
    } else {
        (before / 60, if before == 60 { tr("minute") } else { tr("minutes") })
    };
    if before < 0 { fill(tr("{} {} after"), &[&(-n).to_string(), unit]) } else { fill(tr("{} {} before"), &[&n.to_string(), unit]) }
}

pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if !french() {
        return en;
    }
    fr(en).unwrap_or(en)
}

fn fr(en: &str) -> Option<&'static str> {
    Some(match en {
        "Personal" => "Personnel",
        "Today" => "Aujourd'hui",
        "Day" => "Jour",
        "Week" => "Semaine",
        "Month" => "Mois",
        "Agenda" => "Agenda",
        "New event" => "Nouvel événement",
        "Calendars" => "Calendriers",
        "Subscriptions" => "Abonnements",
        "All day" => "Toute la journée",
        "all day" => "toute la journée",
        "All-day" => "Journée",
        "At the start" => "Au début",
        "day" => "jour",
        "days" => "jours",
        "hour" => "heure",
        "hours" => "heures",
        "minute" => "minute",
        "minutes" => "minutes",
        "{} {} before" => "{} {} avant",
        "{} {} after" => "{} {} après",
        "Week {}" => "Semaine {}",
        "W" => "S",
        "Add an event: “Lunch with Max tomorrow 12:30”" => "Ajouter : « Déjeuner avec Max demain 12h30 »",
        "Settings" => "Réglages",
        "Title" => "Titre",
        "Location" => "Lieu",
        "Notes" => "Notes",
        "Starts" => "Début",
        "Ends" => "Fin",
        "Repeat" => "Répétition",
        "Reminder" => "Rappel",
        "Calendar" => "Calendrier",
        "Color" => "Couleur",
        "Save" => "Enregistrer",
        "Cancel" => "Annuler",
        "Delete" => "Supprimer",
        "Edit" => "Modifier",
        "Duplicate" => "Dupliquer",
        "Close" => "Fermer",
        "Untitled" => "Sans titre",
        "None" => "Aucun",
        "Never" => "Jamais",
        "Does not repeat" => "Ne se répète pas",
        "Every day" => "Tous les jours",
        "Every weekday" => "Du lundi au vendredi",
        "Every week" => "Toutes les semaines",
        "Every month" => "Tous les mois",
        "Every year" => "Tous les ans",
        "Every {} days" => "Tous les {} jours",
        "Every {} weeks" => "Toutes les {} semaines",
        "Every {} months" => "Tous les {} mois",
        "Every {} years" => "Tous les {} ans",
        "on {}" => "le {}",
        "on the {}" => "le {}",
        "on day {}" => "le {}",
        "first" => "premier",
        "second" => "deuxième",
        "third" => "troisième",
        "fourth" => "quatrième",
        "fifth" => "cinquième",
        "last" => "dernier",
        "{} times" => "{} fois",
        "until {}" => "jusqu'au {}",
        "Every" => "Tous les",
        "Year" => "Année",
        "Ends on" => "Se termine",
        "After" => "Après",
        "times" => "fois",
        "Until" => "Jusqu'au",
        "Monthly on day {}" => "Tous les mois le {}",
        "Monthly on the {} {}" => "Tous les mois le {} {}",
        "Repeating event" => "Événement répété",
        "Which events of the series should change?" => "Quels événements de la série faut-il modifier ?",
        "Which events of the series should be deleted?" => "Quels événements de la série faut-il supprimer ?",
        "This event" => "Cet événement",
        "All events" => "Tous les événements",
        "This and following" => "Celui-ci et les suivants",
        "Event moved" => "Événement déplacé",
        "Event saved" => "Événement enregistré",
        "Title, place or notes" => "Titre, lieu ou notes",
        "Search in the events of the calendars shown." => "Recherche dans les événements des calendriers affichés.",
        "No event found" => "Aucun événement trouvé",
        "Upcoming" => "À venir",
        "Past" => "Passés",
        "Not saved" => "Non enregistré",
        "Not saved: the disk is full, or the file is held by another program. Trying again…" => {
            "Non enregistré : le disque est plein, ou un autre programme occupe le fichier. Nouvel essai…"
        }
        "The last changes could not be written on the disk. Quit and lose them?" => {
            "Les derniers changements n'ont pas pu être écrits sur le disque. Quitter et les perdre ?"
        }
        "Everything is saved again" => "Tout est de nouveau enregistré",
        "New calendar" => "Nouveau calendrier",
        "Subscribe" => "S'abonner",
        "Subscribe to a calendar" => "S'abonner à un calendrier",
        "Paste the address of a calendar (.ics or webcal://): school, sports, public holidays… It stays read-only and refreshes every hour." => {
            "Collez l'adresse d'un calendrier (.ics ou webcal://) : école, sport, jours fériés… Il reste en lecture seule et se met à jour toutes les heures."
        }
        "Calendar name" => "Nom du calendrier",
        "Add" => "Ajouter",
        "Import .ics" => "Importer un .ics",
        "Export .ics" => "Exporter en .ics",
        "Import" => "Importer",
        "Export" => "Exporter",
        "Refresh" => "Actualiser",
        "Remove" => "Retirer",
        "Rename" => "Renommer",
        "Show" => "Afficher",
        "Hide" => "Masquer",
        "Read-only" => "Lecture seule",
        "Updated {}" => "Mis à jour {}",
        "Downloading…" => "Téléchargement…",
        "Could not download: {}" => "Téléchargement impossible : {}",
        "{} events imported into {}" => "{} événements importés dans {}",
        "Nothing to import in this file" => "Rien à importer dans ce fichier",
        "Subscribed to {} ({} events)" => "Abonné à {} ({} événements)",
        "Exported to {}" => "Exporté vers {}",
        "Event added: {}" => "Événement ajouté : {}",
        "Event deleted" => "Événement supprimé",
        "Undo" => "Annuler",
        "Nothing planned" => "Rien de prévu",
        "Nothing in the next {} days." => "Rien dans les {} prochains jours.",
        "{} more" => "{} de plus",
        "Now" => "Maintenant",
        "Snooze {}" => "Rappeler dans {}",
        "Dismiss" => "Ignorer",
        "Open" => "Ouvrir",
        "Quit" => "Quitter",
        "In {} min" => "Dans {} min",
        "Starting now" => "Maintenant",
        "Started {} min ago" => "A commencé il y a {} min",
        // settings
        "General" => "Général",
        "Language" => "Langue",
        "System" => "Système",
        "Theme" => "Thème",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "First day of the week" => "Premier jour de la semaine",
        "Automatic" => "Automatique",
        "Monday" => "Lundi",
        "Sunday" => "Dimanche",
        "Saturday" => "Samedi",
        "Time format" => "Format de l'heure",
        "24-hour" => "24 heures",
        "12-hour" => "12 heures",
        "First hour shown" => "Première heure affichée",
        "Week numbers" => "Numéros de semaine",
        "Show the week numbers in the month and the week." => "Afficher les numéros de semaine dans le mois et la semaine.",
        "Default reminder" => "Rappel par défaut",
        "Given to new events." => "Donné aux nouveaux événements.",
        "Reminders" => "Rappels",
        "Reminder style" => "Style des rappels",
        "Plume popup" => "Fenêtre Plume",
        "Windows notification" => "Notification Windows",
        "Keep running near the clock" => "Rester près de l'horloge",
        "Closing the window keeps Plume Calendar running for reminders." => "Fermer la fenêtre laisse Plume Calendar ouvert pour les rappels.",
        "Start with Windows" => "Lancer avec Windows",
        "Starts in the background, near the clock, for reminders." => "Démarre en arrière-plan, près de l'horloge, pour les rappels.",
        "About" => "À propos",
        "Your agenda, offline. Only the calendars you subscribe to go online, to download them." => {
            "Votre agenda, hors ligne. Seuls les calendriers auxquels vous vous abonnez passent par Internet, pour les télécharger."
        }
        "Open the data folder" => "Ouvrir le dossier des données",
        "Back" => "Retour",
        "Search" => "Rechercher",
        "Delete this calendar and its events?" => "Supprimer ce calendrier et ses événements ?",
        "Unsubscribe from this calendar?" => "Se désabonner de ce calendrier ?",
        "Event" => "Événement",
        "Edit event" => "Modifier l'événement",
        "Date" => "Date",
        "Time" => "Heure",
        "Not a date" => "Date non reconnue",
        "Not a time" => "Heure non reconnue",
        "No calendar you can write to" => "Aucun calendrier modifiable",
        "This calendar is read-only" => "Ce calendrier est en lecture seule",
        "Time zone: {}" => "Fuseau horaire : {}",
        "Mo" => "Lu",
        "Tu" => "Ma",
        "We" => "Me",
        "Th" => "Je",
        "Fr" => "Ve",
        "Sa" => "Sa",
        "Su" => "Di",
        "Ends never" => "Sans fin",
        "Count" => "Nombre",
        "End date" => "Date de fin",
        "Reminder: {}" => "Rappel : {}",
        "Minimize" => "Réduire",
        "Maximize" => "Agrandir",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{} of {}", &["3", "10"]), "3 of 10");
        assert_eq!(fill("no holes", &["x"]), "no holes");
    }

    #[test]
    fn formats() {
        FR.store(false, Ordering::Relaxed);
        assert_eq!(time(14 * 3600 + 30 * 60, true), "14:30");
        assert_eq!(time(14 * 3600, false), "2 PM");
        assert_eq!(time(30 * 60, false), "12:30 AM");
        assert_eq!(long_date(Date::new(2026, 11, 11)), "Wednesday, November 11");
        assert_eq!(reminder(600), "10 minutes before");
        assert_eq!(reminder(86_400), "1 day before");
    }

    /// "3/4" in the quick-add box and the date fields: the day first in every language but English (Windows' short
    /// date decides: "M/d/yyyy" in the United States, "dd/MM/yyyy" in Britain), Japanese and Chinese (the month first).
    #[test]
    fn which_number_is_the_day() {
        use plume_ui::lang::Lang;
        assert!(!day_first_for(Lang::En, "M/d/yyyy"));
        assert!(day_first_for(Lang::En, "dd/MM/yyyy"));
        assert!(!day_first_for(Lang::En, "yyyy-MM-dd"));
        assert!(!day_first_for(Lang::En, ""));
        for l in [Lang::Fr, Lang::Es, Lang::De, Lang::It, Lang::Pt, Lang::Nl, Lang::Pl, Lang::Tr] {
            assert!(day_first_for(l, "M/d/yyyy"), "{l:?}");
        }
        assert!(!day_first_for(Lang::Ja, "dd/MM/yyyy"));
        assert!(!day_first_for(Lang::Zh, ""));
    }

    /// Every `tr("…")` of the program has its French.
    #[test]
    fn all_translated() {
        let sources = [
            include_str!("main.rs"),
            include_str!("model.rs"),
            include_str!("reminders.rs"),
            include_str!("popup.rs"),
            include_str!("ui/mod.rs"),
            include_str!("ui/paint.rs"),
            include_str!("ui/views.rs"),
            include_str!("ui/editor.rs"),
            include_str!("ui/settings_view.rs"),
            include_str!("ui/search.rs"),
            include_str!("i18n.rs"),
            include_str!("quickadd.rs"),
            include_str!("sys.rs"),
            include_str!("today.rs"),
        ];
        let mut missing = Vec::new();
        for src in sources {
            let mut rest = src;
            while let Some(k) = rest.find("tr(\"") {
                rest = &rest[k + 4..];
                let Some(end) = rest.find("\")") else { break };
                let key = &rest[..end];
                if !key.contains('"') && key != "…" && fr(key).is_none() && !missing.contains(&key) {
                    missing.push(key);
                }
            }
        }
        assert!(missing.is_empty(), "no French for {missing:?}");
    }
}
