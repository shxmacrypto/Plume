//! "What slows this PC": what was found, each with what it costs, who measured it and what to do; what is worth knowing
//! without being a fault; what was looked at and is fine. Plume Boost changes nothing here: the buttons open the place
//! where it is done.

use super::{App, Hit, Page, draw::ic, paint::decimal, with_app};
use crate::{
    checkup::{self, Brake, Check, Report},
    i18n::{fill, tf},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, Rect, icons::Icon, parts, parts::PAGE_PAD, rect};

/// Where a number comes from.
pub struct Source {
    pub name: &'static str,
    pub url: &'static str,
}

/// Where the button of a card leads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    Page(Page),
    /// A page of Windows' settings, or a program of Windows.
    Open(&'static str),
}

/// What is said of a brake.
pub struct Words {
    pub title: String,
    pub what: String,
    pub cost: String,
    pub source: Option<Source>,
    pub todo: String,
    pub button: Option<(&'static str, Go)>,
}

const PCGH: Source = Source {
    name: "PC Games Hardware, 2026",
    url: "https://www.pcgameshardware.de/RAM-Hardware-154108/Specials/Single-vs-Dual-Channel-Benchmarks-Gaming-1549835/",
};
const MUX: Source = Source { name: "ComputerBase, 2022", url: "https://www.computerbase.de/2022-03/mux-switch-gaming-notebook-test/" };
const HVCI: Source =
    Source { name: "ComputerBase, 2023", url: "https://www.computerbase.de/artikel/betriebssysteme/windows-11-vbs-hvci-spiele-benchmarks.83639/" };
const BAR: Source = Source { name: "Club386, 2026", url: "https://www.club386.com/resizable-bar-on-or-off/" };
const LTT: Source = Source { name: "LTT Labs, 2026", url: "https://www.lttlabs.com/articles/2026/08/24/your-screen-recorder-wants-to-steal-your-frames" };
const VIVOBOOK: Source = Source {
    name: "Notebookcheck, 2023",
    url: "https://www.notebookcheck.net/Asus-VivoBook-Pro-16-2023-Laptop-Review-Core-i9-13900H-RTX-4050-and-3-2K-OLED-augur-well-for-hobbyist-creators.759431.0.html",
};
const YOGA: Source = Source {
    name: "Notebookcheck, 2025",
    url: "https://www.notebookcheck.net/Lenovo-Yoga-Book-9-14-Arrow-Lake-CPU-throttling-is-a-bit-steeper-than-we-would-like.1030850.0.html",
};
const CHARGER: Source = Source { name: "Microsoft", url: "https://support.microsoft.com/en-us/windows/cd304490-7f8c-1838-40a6-3394ff525dbd" };
const SAVER: Source = Source { name: "Microsoft", url: "https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/energy-saver" };
const MODES: Source =
    Source { name: "Microsoft", url: "https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powersetuserconfiguredacpowermode" };
const LOADS: Source = Source { name: "Legit Reviews, 2018", url: "https://www.legitreviews.com/game-load-time-benchmarking-shootout-six-ssds-one-hdd_204468" };
const FULL: Source = Source { name: "How-To Geek", url: "https://www.howtogeek.com/i-filled-my-ssd-to-98-to-see-how-much-performance-id-lose/" };
const LOCKER: Source = Source { name: "Tom's Hardware, 2023", url: "https://www.tomshardware.com/news/windows-software-bitlocker-slows-performance" };
const AV: Source = Source { name: "AV-Comparatives, 2026", url: "https://av-comparatives.org/tests/performance-test-september-2026/" };

const TASKS: Go = Go::Open("taskmgr.exe");

pub fn words(b: &Brake) -> Words {
    let pct = |v: f32| format!("{v:.0}");
    let task_manager = Some((tf("Task Manager", "Gestionnaire des tâches"), TASKS));
    let processor = Some((tf("Processor page", "Page Processeur"), Go::Page(Page::Cpu)));
    let w = |title: String, what: String, cost: &str, source, todo: &str, button| Words { title, what, cost: cost.into(), source, todo: todo.into(), button };
    match b {
        Brake::ThroughIgpu { laptop: true, card } => w(
            tf("The picture goes through the integrated graphics", "L'image passe par la puce graphique intégrée").into(),
            fill(
                tf(
                    "{} draws the games, but each picture is then copied to the integrated graphics, which the laptop's screen is wired to.",
                    "{} calcule les jeux, mais chaque image est ensuite copiée vers la puce intégrée, à laquelle l'écran du portable est relié.",
                ),
                &[card],
            ),
            tf(
                "14 % and 19 % fewer frames per second on two gaming laptops, at 1080p.",
                "14 % et 19 % d'images par seconde en moins sur deux portables de jeu, en 1080p.",
            ),
            Some(MUX),
            tf(
                "If your laptop has the option, choose the dedicated graphics (MUX switch) in its maker's app or in the BIOS. It uses more battery. Without the option, a screen plugged into the dedicated card does the same.",
                "Si votre portable a l'option, choisissez la carte dédiée (MUX) dans l'application du fabricant ou dans le BIOS. La batterie dure alors moins longtemps. Sans l'option, un écran branché sur la carte dédiée fait pareil.",
            ),
            None,
        ),
        Brake::ThroughIgpu { laptop: false, card } => w(
            tf("A screen is plugged into the wrong port", "Un écran est branché sur la mauvaise prise").into(),
            fill(
                tf(
                    "It is wired to the integrated graphics, not to {}: each picture of a game makes a detour.",
                    "Il est relié à la puce graphique intégrée, pas à {} : chaque image d'un jeu fait un détour.",
                ),
                &[card],
            ),
            tf(
                "The same detour cost 14 % and 19 % of the frames per second on two gaming laptops.",
                "Le même détour a coûté 14 % et 19 % des images par seconde sur deux portables de jeu.",
            ),
            Some(MUX),
            tf(
                "Plug the screen's cable into the graphics card itself. On a laptop, try another port: some are wired to the dedicated card.",
                "Branchez le câble de l'écran sur la carte graphique elle-même. Sur un portable, essayez une autre prise : certaines sont reliées à la carte dédiée.",
            ),
            None,
        ),
        Brake::OneStick => w(
            tf("One memory stick instead of two", "Une seule barrette de mémoire au lieu de deux").into(),
            tf(
                "With one stick, the processor reads the memory through one channel: half the speed.",
                "Avec une seule barrette, le processeur lit la mémoire par un seul canal : moitié moins vite.",
            )
            .into(),
            tf(
                "With two sticks, up to 28 % more in the slowest moments of a game, 11 % in another, almost nothing in a third.",
                "Avec deux barrettes, jusqu'à 28 % de plus dans les moments les plus lents d'un jeu, 11 % dans un autre, presque rien dans un troisième.",
            ),
            Some(PCGH),
            tf(
                "Add a second stick of the same size and speed, in the slot the PC's manual gives.",
                "Ajoutez une deuxième barrette de même taille et de même vitesse, dans l'emplacement qu'indique le manuel du PC.",
            ),
            None,
        ),
        Brake::MemorySpeed(now, best) => w(
            fill(tf("Memory at {} MT/s, made for {}", "Mémoire à {} MT/s, faite pour {}"), &[&now.to_string(), &best.to_string()]),
            tf("The memory runs below the speed it announces.", "La mémoire tourne sous la vitesse qu'elle annonce.").into(),
            tf("It depends on the game and the processor.", "Cela dépend du jeu et du processeur."),
            None,
            tf(
                "If the processor allows this speed, it is set in the PC's BIOS. Some processors limit it: it is then normal.",
                "Si le processeur permet cette vitesse, elle se règle dans le BIOS du PC. Certains processeurs la limitent : c'est alors normal.",
            ),
            None,
        ),
        Brake::MemoryFull(p) => w(
            fill(tf("Memory {} % full", "Mémoire pleine à {} %"), &[&pct(*p)]),
            tf(
                "Windows then moves memory to the disk and back, and everything waits for it.",
                "Windows déplace alors de la mémoire vers le disque et retour, et tout l'attend.",
            )
            .into(),
            tf("Programs that freeze for a moment when you go back to them.", "Des programmes qui se figent un instant quand vous y revenez."),
            None,
            tf(
                "Close what uses the most of it. If it is always this full, more memory is the only real cure: programs that \"free\" memory make it worse.",
                "Fermez ce qui en utilise le plus. Si elle est toujours aussi pleine, ajouter de la mémoire est le seul vrai remède : les programmes qui « libèrent » la mémoire aggravent les choses.",
            ),
            task_manager,
        ),
        Brake::SmallBar(card) => w(
            tf("Resizable BAR is off", "Resizable BAR est désactivé").into(),
            fill(
                tf(
                    "The processor reaches the memory of {} through a small window instead of all of it.",
                    "Le processeur accède à la mémoire de {} par une petite fenêtre au lieu de la voir en entier.",
                ),
                &[card],
            ),
            tf("1 to 17 % more frames per second once on, depending on the game.", "1 à 17 % d'images par seconde en plus une fois activé, selon le jeu."),
            Some(BAR),
            tf(
                "In the PC's BIOS, turn on \"Above 4G Decoding\" and \"Resizable BAR\" (\"Smart Access Memory\" for AMD). An older PC may not have them.",
                "Dans le BIOS du PC, activez « Above 4G Decoding » et « Resizable BAR » (« Smart Access Memory » chez AMD). Un PC plus ancien peut ne pas les avoir.",
            ),
            None,
        ),
        Brake::Capped { max } => w(
            fill(tf("The power plan holds the processor at {} %", "Le mode d'alimentation retient le processeur à {} %"), &[&max.to_string()]),
            tf(
                "Its maximum state is below 100 % while the PC is plugged in. Even 99 % can take the turbo away.",
                "Son état maximal est sous 100 % alors que le PC est branché. Même 99 % peut enlever le turbo.",
            )
            .into(),
            tf(
                "The gap between the base clock and the turbo of your processor, on everything it does.",
                "L'écart entre la fréquence de base et le turbo de votre processeur, sur tout ce qu'il fait.",
            ),
            None,
            tf(
                "Set the maximum back to 100 %, unless you chose it to keep the PC cool and quiet.",
                "Remettez le maximum à 100 %, sauf si vous l'avez choisi pour garder le PC frais et silencieux.",
            ),
            processor,
        ),
        Brake::NoTurbo => w(
            tf("The turbo is off", "Le turbo est désactivé").into(),
            tf(
                "The power plan forbids the processor to go above its base clock while the PC is plugged in.",
                "Le mode d'alimentation interdit au processeur de dépasser sa fréquence de base alors que le PC est branché.",
            )
            .into(),
            tf(
                "The gap between the base clock and the turbo of your processor, on everything it does.",
                "L'écart entre la fréquence de base et le turbo de votre processeur, sur tout ce qu'il fait.",
            ),
            None,
            tf(
                "Turn it back on, unless you turned it off to keep the PC cool and quiet.",
                "Réactivez-le, sauf si vous l'avez coupé pour garder le PC frais et silencieux.",
            ),
            processor,
        ),
        Brake::EnergySaver => w(
            tf("The energy saver is on", "L'économiseur d'énergie est actif").into(),
            tf(
                "Windows favours saving over speed while the PC is plugged in: the screen is dimmer, and the power mode can no longer be chosen in Settings.",
                "Windows préfère l'économie à la vitesse alors que le PC est branché : l'écran est moins lumineux, et le mode d'alimentation ne se choisit plus dans les Paramètres.",
            )
            .into(),
            tf(
                "No reliable measurement found: it depends on the PC and its processor.",
                "Aucune mesure fiable trouvée : cela dépend du PC et de son processeur.",
            ),
            Some(SAVER),
            tf(
                "Turn it off when you need speed, or let it come on by itself when the battery is low.",
                "Coupez-le quand il faut de la vitesse, ou laissez-le s'activer seul quand la batterie est basse.",
            ),
            Some((tf("Power settings", "Paramètres d'alimentation"), Go::Open("ms-settings:powersleep"))),
        ),
        Brake::SavingMode => w(
            tf("The power mode favours saving", "Le mode d'alimentation de Windows 11 favorise l'économie").into(),
            tf(
                "Windows 11 is on \"Best power efficiency\" while the PC is plugged in: the processor speeds up later.",
                "Windows 11 est sur « Meilleure efficacité énergétique » alors que le PC est branché : le processeur accélère plus tard.",
            )
            .into(),
            tf(
                "No reliable measurement found: it depends on the PC and its processor.",
                "Aucune mesure fiable trouvée : cela dépend du PC et de son processeur.",
            ),
            Some(MODES),
            tf(
                "Choose Balanced or Best performance, unless you chose it to keep the PC cool and quiet.",
                "Choisissez Équilibré ou Meilleures performances, sauf si vous l'avez choisi pour garder le PC frais et silencieux.",
            ),
            processor,
        ),
        Brake::Limited { now, times } => w(
            tf("The processor is being held back", "Le processeur est bridé").into(),
            match now {
                Some(n) => fill(
                    tf(
                        "The PC limits it to {} % of its speed right now: heat, or not enough power.",
                        "Le PC le limite à {} % de sa vitesse en ce moment : la chaleur, ou pas assez de courant.",
                    ),
                    &[&pct(*n)],
                ),
                None => fill(
                    tf(
                        "Windows noted it {} times in 7 days: heat, or not enough power.",
                        "Windows l'a noté {} fois en 7 jours : la chaleur, ou pas assez de courant.",
                    ),
                    &[&times.to_string()],
                ),
            },
            tf("Up to 25 % on a thin laptop under a long load.", "Jusqu'à 25 % sur un portable fin pendant une longue charge."),
            Some(YOGA),
            tf(
                "Free the air vents and clean out the dust. On a laptop, use its own charger, and its performance mode when you need speed.",
                "Dégagez les aérations et enlevez la poussière. Sur un portable, utilisez son propre chargeur, et son mode performance quand il faut de la vitesse.",
            ),
            None,
        ),
        Brake::WeakCharger(mw) => w(
            tf("The charger does not give enough", "Le chargeur ne fournit pas assez").into(),
            fill(
                tf("The PC is plugged in, and yet the battery empties at {} W.", "Le PC est branché, et pourtant la batterie se vide à {} W."),
                &[&format!("{:.0}", *mw as f32 / 1000.0)],
            ),
            tf(
                "No reliable measurement found. Many laptops lower their speed when power runs short.",
                "Aucune mesure fiable trouvée. Beaucoup de portables baissent leur vitesse quand le courant manque.",
            ),
            Some(CHARGER),
            tf(
                "Use the charger sold with the PC, or one of at least the same power, plugged into the PC rather than through a dock.",
                "Utilisez le chargeur vendu avec le PC, ou un autre au moins aussi puissant, branché sur le PC plutôt que par une station d'accueil.",
            ),
            None,
        ),
        Brake::OnBattery => w(
            tf("The PC runs on battery", "Le PC est sur batterie").into(),
            tf("Laptops hold themselves back to make it last.", "Les portables se retiennent pour la faire durer.").into(),
            tf(
                "46 % slower on one core and 27 % on all cores, on one laptop with a Core i9.",
                "46 % plus lent sur un cœur et 27 % sur tous les cœurs, sur un portable avec un Core i9.",
            ),
            Some(VIVOBOOK),
            tf("Plug it in to play or for long work, then check again.", "Branchez-le pour jouer ou pour un long travail, puis vérifiez à nouveau."),
            None,
        ),
        Brake::Recorder(name) => w(
            fill(tf("{} is open", "{} est ouvert"), &[name]),
            tf("It copies and draws the screen as long as it runs.", "Il copie et dessine l'écran tant qu'il tourne.").into(),
            tf(
                "While recording: 5 to 19 % fewer frames per second with OBS, 11 to 20 % with Streamlabs, about 3 % with NVIDIA's own recorder.",
                "Pendant l'enregistrement : 5 à 19 % d'images par seconde en moins avec OBS, 11 à 20 % avec Streamlabs, environ 3 % avec l'enregistreur de NVIDIA.",
            ),
            Some(LTT),
            tf(
                "Close it when you do not record. For a simple recording, the one of your graphics card costs less.",
                "Fermez-le quand vous n'enregistrez pas. Pour un simple enregistrement, celui de votre carte graphique coûte moins.",
            ),
            None,
        ),
        Brake::Hog(h) => w(
            fill(tf("{} uses {} % of the processor", "{} utilise {} % du processeur"), &[&h.name, &pct(h.pct)]),
            tf("Measured over three seconds, while it was in the background.", "Mesuré pendant trois secondes, alors qu'il était à l'arrière-plan.").into(),
            tf("What it takes, the rest of the PC does not have.", "Ce qu'il prend, le reste du PC ne l'a pas."),
            None,
            tf(
                "Normal for a game, a video being made or an update. If you do not know why it works, look at it in Task Manager.",
                "Normal pour un jeu, une vidéo en préparation ou une mise à jour. Si vous ne savez pas pourquoi il travaille, regardez-le dans le Gestionnaire des tâches.",
            ),
            task_manager,
        ),
        Brake::TwoAntivirus(names) => w(
            tf("Two antiviruses are on", "Deux antivirus sont actifs").into(),
            fill(tf("{}: each one checks every file that opens.", "{} : chacun vérifie tous les fichiers ouverts."), &[&names.join(" + ")]),
            tf("No reliable measurement found, but the work is done twice.", "Aucune mesure fiable trouvée, mais le travail est fait deux fois."),
            None,
            tf("Keep one and uninstall the other. Never stay without any.", "Gardez-en un et désinstallez l'autre. Ne restez jamais sans aucun."),
            Some((tf("Installed apps", "Applications installées"), Go::Open("ms-settings:appsfeatures"))),
        ),
        Brake::Screen(_, s) => w(
            fill(tf("Screen {}: {} Hz", "Écran {} : {} Hz"), &[&s.number.to_string(), &s.hz.to_string()]),
            fill(tf("It can do {} Hz at this size.", "Il peut faire {} Hz à cette taille."), &[&s.best.to_string()]),
            &fill(
                tf("A new picture every {} ms instead of every {} ms.", "Une nouvelle image toutes les {} ms au lieu de toutes les {} ms."),
                &[&decimal(&format!("{:.1}", 1000.0 / s.hz as f32)), &decimal(&format!("{:.1}", 1000.0 / s.best as f32))],
            ),
            None,
            tf(
                "Choose the highest rate in Windows' advanced display settings.",
                "Choisissez la fréquence la plus haute dans les paramètres d'affichage avancés de Windows.",
            ),
            Some((tf("Display settings", "Paramètres d'affichage"), Go::Open("ms-settings:display-advanced"))),
        ),
        Brake::HardDisk => w(
            tf("Windows is on a hard disk", "Windows est sur un disque dur").into(),
            tf(
                "A hard disk moves an arm to each file. Starting Windows and opening programs are thousands of small files.",
                "Un disque dur déplace un bras vers chaque fichier. Démarrer Windows et ouvrir des programmes, ce sont des milliers de petits fichiers.",
            )
            .into(),
            tf(
                "A game that loads in 34 s from an SSD needs 42 s from a hard disk. For Windows itself the gap is usually wider.",
                "Un jeu qui se charge en 34 s depuis un SSD en demande 42 depuis un disque dur. Pour Windows lui-même, l'écart est en général plus grand.",
            ),
            Some(LOADS),
            tf(
                "Move Windows to an SSD, even a small one: no setting comes close to it.",
                "Mettez Windows sur un SSD, même petit : aucun réglage ne s'en approche.",
            ),
            None,
        ),
        Brake::DiskFull(p) => w(
            fill(tf("Only {} % of the Windows disk is free", "Il ne reste que {} % de libre sur le disque de Windows"), &[&pct(*p)]),
            tf(
                "An SSD needs empty room to write quickly, and Windows needs some to update.",
                "Un SSD a besoin de place vide pour écrire vite, et Windows pour se mettre à jour.",
            )
            .into(),
            tf(
                "On an SSD 95 % full, some writes were more than five times slower. Games loaded just as fast.",
                "Sur un SSD plein à 95 %, certaines écritures étaient plus de cinq fois plus lentes. Les jeux se chargeaient aussi vite.",
            ),
            Some(FULL),
            tf("Free some space: 10 to 15 % is comfortable.", "Libérez de la place : 10 à 15 %, c'est confortable."),
            Some((tf("Storage settings", "Paramètres de stockage"), Go::Open("ms-settings:storagesense"))),
        ),
        Brake::Cable(name, mbps) => w(
            fill(tf("{}: only {} Mb/s", "{} : seulement {} Mb/s"), &[name, &mbps.to_string()]),
            tf(
                "Network cards of today carry 1,000 Mb/s or more. A damaged or old cable falls to 100.",
                "Les cartes réseau actuelles font 1 000 Mb/s ou plus. Un câble abîmé ou ancien tombe à 100.",
            )
            .into(),
            tf(
                "Downloads stop at about 12 MB/s, whatever your internet connection.",
                "Les téléchargements plafonnent à environ 12 Mo/s, quelle que soit votre connexion internet.",
            ),
            None,
            tf(
                "Try another cable (Cat 5e or better) and another port of the box. If the box only does 100 Mb/s, it is normal.",
                "Essayez un autre câble (Cat 5e ou mieux) et une autre prise de la box. Si la box ne fait que 100 Mb/s, c'est normal.",
            ),
            None,
        ),
        Brake::MakerMode(app) => w(
            tf("Your laptop's own performance mode", "Le mode performance de votre portable").into(),
            fill(
                tf(
                    "Laptops have a quiet, a balanced and a performance mode of their own ({}). Windows does not say which one is on.",
                    "Les portables ont leur propre mode silencieux, équilibré ou performance ({}). Windows ne dit pas lequel est actif.",
                ),
                &[app],
            ),
            tf(
                "On one laptop with a Core i9, the quiet mode was 63 % slower than the performance one, and the standard mode 16 %.",
                "Sur un portable avec un Core i9, le mode silencieux était 63 % plus lent que le mode performance, et le mode standard 16 %.",
            ),
            Some(VIVOBOOK),
            tf(
                "Look at it before anything else: no Windows setting weighs as much. The fans are louder in performance mode.",
                "Regardez-le avant tout le reste : aucun réglage de Windows ne pèse autant. Les ventilateurs font plus de bruit en mode performance.",
            ),
            None,
        ),
        Brake::Startup(names) => w(
            fill(tf("{} programs start with Windows", "{} programmes démarrent avec Windows"), &[&names.len().to_string()]),
            {
                let first = names.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                let more = names.len().saturating_sub(6);
                if more > 0 {
                    fill(tf("{} and {} more. Apps from the Store are not counted.", "{} et {} autres. Les applications du Store ne sont pas comptées."), &[&first, &more.to_string()])
                } else {
                    format!("{first}.")
                }
            },
            tf(
                "No reliable measurement found: a few seconds after sign-in, and memory all day for those that stay open.",
                "Aucune mesure fiable trouvée : quelques secondes après la connexion, et de la mémoire toute la journée pour ceux qui restent ouverts.",
            ),
            None,
            tf(
                "In Windows' list, switch off those you do not need at once: they still open when you start them. Leave what protects the PC, its sound and its touchpad.",
                "Dans la liste de Windows, coupez ceux dont vous n'avez pas besoin tout de suite : ils s'ouvrent toujours quand vous les lancez. Laissez ce qui protège le PC, son son et son pavé tactile.",
            ),
            Some((tf("Startup apps", "Applications de démarrage"), Go::Open("ms-settings:startupapps"))),
        ),
        Brake::Antivirus(name) => w(
            fill(tf("Your antivirus: {}", "Votre antivirus : {}"), &[name]),
            tf("It replaces the one of Windows. Some weigh more than others.", "Il remplace celui de Windows. Certains pèsent plus que d'autres.").into(),
            tf(
                "In one comparison the lightest had an impact score of 3.1 and Microsoft Defender 13.5 (lower is better).",
                "Dans un comparatif, le plus léger a un score d'impact de 3,1 et Microsoft Defender 13,5 (plus bas, c'est mieux).",
            ),
            Some(AV),
            tf(
                "Look up yours in the comparison. Changing it can help; staying without one is never worth it.",
                "Cherchez le vôtre dans le comparatif. En changer peut aider ; rester sans antivirus n'en vaut jamais la peine.",
            ),
            None,
        ),
        Brake::Encrypted => w(
            tf("The disk is encrypted", "Le disque est chiffré").into(),
            tf("Without your key, nobody reads your files on a lost or stolen PC.", "Sans votre clé, personne ne lit vos fichiers sur un PC perdu ou volé.")
                .into(),
            tf(
                "Up to 45 % on small writes on a very fast SSD, and 3 % when reading a large file. In games and daily use it is hard to notice.",
                "Jusqu'à 45 % sur les petites écritures d'un SSD très rapide, et 3 % en lecture d'un gros fichier. En jeu et au quotidien, cela se remarque à peine.",
            ),
            Some(LOCKER),
            tf("Keep it on, above all on a laptop. Plume Boost does not touch it.", "Gardez-le, surtout sur un portable. Plume Boost n'y touche pas."),
            None,
        ),
        Brake::Integrity => w(
            tf("Memory integrity is on", "L'intégrité de la mémoire est active").into(),
            tf(
                "Windows checks each driver in a place malware cannot reach.",
                "Windows vérifie chaque pilote dans un endroit que les logiciels malveillants ne peuvent pas atteindre.",
            )
            .into(),
            tf(
                "6 % fewer frames per second on a Ryzen 7 5800X when the processor is the limit (720p). Less when the graphics card is.",
                "6 % d'images par seconde en moins sur un Ryzen 7 5800X quand le processeur est la limite (720p). Moins quand c'est la carte graphique.",
            ),
            Some(HVCI),
            tf("Keep it on: it protects the whole PC. Plume Boost does not touch it.", "Gardez-la : elle protège tout le PC. Plume Boost n'y touche pas."),
            None,
        ),
    }
}

/// What was looked at, in a few words that read well after a tick.
fn check_name(c: Check) -> &'static str {
    match c {
        Check::Screens => tf("Screens at their best rate", "Écrans à leur meilleure fréquence"),
        Check::Path => tf("Screens on the dedicated graphics card", "Écrans sur la carte graphique dédiée"),
        Check::Sticks => tf("Number of memory sticks", "Nombre de barrettes de mémoire"),
        Check::MemorySpeed => tf("Memory speed", "Vitesse de la mémoire"),
        Check::MemoryUse => tf("Room left in memory", "Place libre en mémoire"),
        Check::Bar => "Resizable BAR",
        Check::Plan => tf("Processor limits of the power plan", "Limites du processeur dans le mode d'alimentation"),
        Check::Saver => tf("Energy saver and power mode", "Économiseur d'énergie et mode d'alimentation"),
        Check::Limits => tf("Processor held back by heat or power", "Processeur bridé par la chaleur ou le courant"),
        Check::Power => tf("Charger", "Chargeur"),
        Check::Recorders => tf("Screen recorders", "Enregistreurs d'écran"),
        Check::Hogs => tf("Programs busy in the background", "Programmes occupés à l'arrière-plan"),
        Check::Antivirus => tf("One antivirus only", "Un seul antivirus"),
        Check::Disk => tf("Windows disk", "Disque de Windows"),
        Check::Cables => tf("Network cable", "Câble réseau"),
    }
}

impl App {
    /// Looks at the PC on another thread; the page shows the answer when it comes.
    pub fn check_now(&mut self, cx: &mut Cx) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.repaint();
        let (be, sender) = (self.be.clone(), cx.sender());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let r = checkup::judge(&checkup::look(&be));
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.checking = false;
                    app.note(format!("checked: {} found, {} not read", r.found.len(), r.unread.len()));
                    app.report = Some(r);
                    cx.repaint();
                }
            });
        });
    }

    /// The button of the i-th brake found, or its source.
    pub fn slow_act(&mut self, h: &Hit, cx: &mut Cx) {
        let Some(r) = &self.report else { return };
        let of = |known: &bool, i: &usize| if *known { r.know.get(*i) } else { r.found.get(*i) }.map(words);
        let target = match h {
            Hit::BrakeSource(known, i) => of(known, i).and_then(|w| w.source).map(|s| s.url),
            Hit::BrakeGo(known, i) => match of(known, i).and_then(|w| w.button).map(|b| b.1) {
                Some(Go::Page(p)) => {
                    self.go(p, cx);
                    None
                }
                Some(Go::Open(t)) => Some(t),
                None => None,
            },
            _ => None,
        };
        if let Some(t) = target {
            if !self.be.is_test() {
                self.win.open(t);
            }
            self.note(format!("open {t}"));
        }
    }

    pub fn paint_slow(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let sub = tf(
            "What really holds a PC back, looked for on yours. Plume Boost only reads: you decide.",
            "Ce qui freine vraiment un PC, cherché sur le vôtre. Plume Boost ne fait que lire : c'est vous qui décidez.",
        );
        let top = self.page_title(c, page, tf("What slows this PC", "Ce qui freine ce PC"), sub);
        let area = rect(page.x, top, page.w, page.h - top);
        let mut y = self.begin_scroll(c, area);
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);

        // the answer in one line, and the button to ask again
        let report = self.report.clone();
        let n = report.as_ref().map_or(0, |r| r.found.len());
        let (icon, ink, title): (&Icon, Color, String) = match (&report, n) {
            (None, _) => (&ic::MAGNIFIER, p.accent, tf("Looking at this PC…", "Examen de ce PC…").into()),
            (_, 0) => (&ic::OK, p.green, tf("Nothing found that slows this PC", "Rien trouvé qui freine ce PC").into()),
            (_, 1) => (&ic::WARN, p.orange, tf("1 thing slows this PC", "1 chose freine ce PC").into()),
            _ => (&ic::WARN, p.orange, fill(tf("{} things slow this PC", "{} choses freinent ce PC"), &[&n.to_string()])),
        };
        let head = rect(x, y, w, 68.0);
        c.card(head);
        let b = Btn::new(if self.checking { tf("Checking…", "Vérification…") } else { tf("Check again", "Vérifier à nouveau") });
        let left = self.button_left_of(c, head.right() - 18.0, head.y, head.h, &b, self.checking, Hit::CheckAgain);
        c.icon(icon, rect(head.x + 18.0, head.y + 24.0, 20.0, 20.0), ink);
        let tx = head.x + 52.0;
        c.text(&title, rect(tx, head.y + 12.0, left - tx - 12.0, 24.0), Font::Title, p.t1, Align::Left);
        let line = tf("About 3 seconds, most of them watching the processor.", "Environ 3 secondes, surtout pour observer le processeur.");
        c.text(line, rect(tx, head.y + 36.0, left - tx - 12.0, 18.0), Font::Small, p.t3, Align::Left);
        y = head.bottom() + 24.0;

        if let Some(r) = report {
            y = self.slow_report(c, x, y, w, &r);
        }
        y = c.group_title(x, y, w, tf("What Plume Boost cannot see", "Ce que Plume Boost ne voit pas"));
        y = self.folds(
            c,
            x,
            y,
            w,
            &[
                (
                    "xmp",
                    tf("The fast profile of the memory (XMP, EXPO)", "Le profil rapide de la mémoire (XMP, EXPO)"),
                    tf(
                        "When it is off, the memory announces its ordinary speed, so nothing looks wrong. If you bought fast memory, compare the speed on its box with the one in Task Manager (Performance, Memory). The profile is turned on in the BIOS; it is an overclock, and some PCs are not stable with it.",
                        "Quand il est désactivé, la mémoire annonce sa vitesse ordinaire, donc rien ne paraît anormal. Si vous avez acheté de la mémoire rapide, comparez la vitesse de la boîte avec celle du Gestionnaire des tâches (Performances, Mémoire). Le profil s'active dans le BIOS ; c'est un overclocking, et certains PC ne sont pas stables avec.",
                    ),
                ),
                (
                    "heat",
                    tf("Heat during a game", "La chaleur pendant un jeu"),
                    tf(
                        "This check sees the processor as it is now. Heat comes after ten minutes of load: play, come back here with the game still open, and check again.",
                        "Cette vérification voit le processeur tel qu'il est maintenant. La chaleur vient après dix minutes de charge : jouez, revenez ici avec le jeu encore ouvert, et vérifiez à nouveau.",
                    ),
                ),
            ],
        ) + 24.0;
        self.end_scroll(c, area, y);
    }

    fn slow_report(&mut self, c: &mut Canvas, x: f32, mut y: f32, w: f32, r: &Report) -> f32 {
        let p = self.pal.clone();
        if !r.found.is_empty() {
            y = c.group_title(x, y, w, tf("Found on this PC", "Trouvé sur ce PC"));
            for (i, b) in r.found.iter().enumerate() {
                y = self.brake_card(c, x, y, w, &words(b), false, i) + 12.0;
            }
            y += 12.0;
        }
        if !r.know.is_empty() {
            y = c.group_title(x, y, w, tf("Worth knowing", "Bon à savoir"));
            for (i, b) in r.know.iter().enumerate() {
                y = self.brake_card(c, x, y, w, &words(b), true, i) + 12.0;
            }
            y += 12.0;
        }
        for (list, title, icon, ink) in [
            (&r.fine, tf("Looked at, and fine", "Vérifié, tout va bien"), &ic::OK, p.green),
            (&r.unread, tf("Could not be read on this PC", "Illisible sur ce PC"), &ic::WARN, p.t3),
        ] {
            if list.is_empty() {
                continue;
            }
            y = c.group_title(x, y, w, title);
            const ROW: f32 = 30.0;
            let rows = list.len().div_ceil(2);
            let card = rect(x, y, w, rows as f32 * ROW + 20.0);
            c.card(card);
            let half = (w - 36.0) / 2.0;
            for (i, k) in list.iter().enumerate() {
                let q = rect(x + 18.0 + (i / rows) as f32 * half, y + 10.0 + (i % rows) as f32 * ROW, half, ROW);
                c.icon(icon, rect(q.x, q.y + 7.0, 16.0, 16.0), ink);
                c.text(check_name(*k), rect(q.x + 26.0, q.y, q.w - 34.0, ROW), Font::Body, p.t2, Align::Left);
            }
            y = card.bottom() + 24.0;
        }
        y
    }

    /// One brake: its name, what happens, then what it costs (with its source) and what to do, each after its label.
    #[allow(clippy::too_many_arguments)]
    fn brake_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, b: &Words, known: bool, i: usize) -> f32 {
        let p = self.pal.clone();
        let inner = w - 36.0;
        let (cost, todo) = (tf("What it costs", "Ce que ça coûte"), tf("What to do", "Que faire"));
        let label = c.text_width(cost, Font::SmallBold).max(c.text_width(todo, Font::SmallBold)).ceil() + 20.0;
        let btn = b.button.map(|(l, _)| Btn::new(l));
        let bw = btn.as_ref().map_or(0.0, |b| c.btn_w(b) + 20.0);
        let (cw, tw) = (inner - label, inner - label - bw);
        let what_h = c.text_height(&b.what, inner, Font::Body);
        let cost_h = c.text_height(&b.cost, cw, Font::Body);
        let todo_h = c.text_height(&b.todo, tw, Font::Body).max(if btn.is_some() { parts::BTN_H } else { 0.0 });
        let source_h = if b.source.is_some() { 24.0 } else { 0.0 };
        let card = rect(x, y, w, 16.0 + 26.0 + what_h + 14.0 + cost_h + source_h + 12.0 + todo_h + 16.0);
        c.card(card);
        let (lx, tx) = (x + 18.0, x + 18.0 + label);
        let mut py = y + 16.0;
        c.icon(if known { &ic::MAGNIFIER } else { &ic::WARN }, rect(lx, py + 2.0, 16.0, 16.0), if known { p.t3 } else { p.orange });
        c.text(&b.title, rect(lx + 26.0, py - 1.0, inner - 26.0, 22.0), Font::Title, p.t1, Align::Left);
        py += 26.0;
        c.text_block(&b.what, rect(lx, py, inner, what_h), Font::Body, p.t2);
        py += what_h + 14.0;
        c.text(cost, rect(lx, py, label, 18.0), Font::SmallBold, p.t3, Align::Left);
        c.text_block(&b.cost, rect(tx, py, cw, cost_h), Font::Body, p.t1);
        py += cost_h;
        if let Some(s) = &b.source {
            let words = fill(tf("Source: {}", "Source : {}"), &[s.name]);
            let r = rect(tx, py + 3.0, c.text_width(&words, Font::Small).ceil() + 2.0, 18.0);
            let hit = Hit::BrakeSource(known, i);
            c.text(&words, r, Font::Small, p.accent, Align::Left);
            if self.hovered(&hit) {
                c.hline(r.x, r.bottom() - 1.0, r.w, p.accent);
            }
            c.tip(r, s.url, &hit);
            self.hit(r, hit);
            py += source_h;
        }
        py += 12.0;
        c.text(todo, rect(lx, py, label, 18.0), Font::SmallBold, p.t3, Align::Left);
        c.text_block(&b.todo, rect(tx, py, tw, todo_h), Font::Body, p.t1);
        if let Some(btn) = &btn {
            self.button_left_of(c, card.right() - 18.0, py, todo_h, btn, false, Hit::BrakeGo(known, i));
        }
        card.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkup::Facts;

    /// Every brake says something everywhere, and its sources are safe addresses.
    #[test]
    fn every_brake_has_its_words() {
        let mut facts = vec![Facts::bad(), Facts { plugged: Some(false), battery: true, ..Facts::good() }];
        facts[0].battery = true;
        facts[0].rates =
            crate::slower::Rates { screens: vec![crate::slower::Screen { number: 1, hz: 60, best: 144, ..Default::default() }], memory: Some((1, 2)) };
        (facts[0].plan_max, facts[0].turbo, facts[0].saving_mode) = (Some(80), Some(false), Some(true));
        facts[0].starting = (0..9).map(|n| format!("Program {n}")).collect();
        facts.push(Facts { antivirus: Some(vec!["One".into()]), firmware_limits: Some(4), encrypted: Some(true), ..Facts::good() });
        let mut kinds = std::collections::HashSet::new();
        for f in &facts {
            let r = checkup::judge(f);
            for b in r.found.iter().chain(&r.know) {
                kinds.insert(std::mem::discriminant(b));
                let w = words(b);
                for t in [&w.title, &w.what, &w.cost, &w.todo] {
                    assert!(!t.is_empty() && !t.contains("{}"), "{b:?}: {t}");
                }
                assert!(w.source.is_none_or(|s| s.url.starts_with("https://") && !s.name.is_empty()));
            }
        }
        assert_eq!(kinds.len(), 24);
    }
}
