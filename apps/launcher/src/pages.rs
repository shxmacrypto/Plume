//! Windows' settings pages: their "ms-settings:" address, their name in English and in French, and the words
//! people type to find them (English and French in `PAGES`, the nine other languages of the suite in `MORE_WORDS`;
//! all of them are always searched, whatever the launcher's language).

use crate::rank::{fold, score};

impl Page {
    /// Its name in the interface's language.
    pub fn title(&self, french: bool) -> &'static str {
        crate::i18n_more::tr(self.en).unwrap_or(if french { self.fr } else { self.en })
    }
}

pub struct Page {
    pub uri: &'static str,
    pub en: &'static str,
    pub fr: &'static str,
    /// Words, separated by commas.
    pub words: &'static str,
}

const fn p(uri: &'static str, en: &'static str, fr: &'static str, words: &'static str) -> Page {
    Page { uri, en, fr, words }
}

pub const PAGES: &[Page] = &[
    p("ms-settings:display", "Display", "Écran", "screen, resolution, scale, brightness, monitor, résolution, échelle, luminosité, moniteur, affichage"),
    p("ms-settings:nightlight", "Night light", "Éclairage nocturne", "blue light, warm, lumière bleue, nuit"),
    p("ms-settings:sound", "Sound", "Son", "audio, volume, speakers, microphone, output, input, haut-parleurs, micro, sortie, entrée"),
    p("ms-settings:apps-volume", "Volume mixer", "Mélangeur de volume", "app volume, app sound, volume des applications"),
    p("ms-settings:notifications", "Notifications", "Notifications", "alerts, do not disturb, focus, alertes, ne pas déranger"),
    p("ms-settings:quiethours", "Do not disturb", "Ne pas déranger", "focus, quiet hours, concentration"),
    p("ms-settings:powersleep", "Power & sleep", "Alimentation et mise en veille", "sleep, screen off, power, veille, énergie, alimentation"),
    p("ms-settings:batterysaver", "Battery", "Batterie", "battery saver, économiseur de batterie, power"),
    p("ms-settings:storagesense", "Storage", "Stockage", "disk space, storage sense, cleanup, espace disque, assistant stockage, nettoyage"),
    p("ms-settings:multitasking", "Multitasking", "Multitâche", "snap, alt tab, virtual desktops, ancrage, bureaux virtuels"),
    p("ms-settings:clipboard", "Clipboard", "Presse-papiers", "clipboard history, historique du presse-papiers, copy, paste, copier, coller"),
    p("ms-settings:remotedesktop", "Remote Desktop", "Bureau à distance", "rdp, remote, à distance"),
    p(
        "ms-settings:about",
        "About this PC",
        "Informations système",
        "about, system, pc name, rename, specs, version, windows version, à propos, nom du pc, renommer, caractéristiques",
    ),
    p("ms-settings:bluetooth", "Bluetooth & devices", "Bluetooth et appareils", "bluetooth, pair, devices, appareils, associer, casque, headphones"),
    p("ms-settings:printers", "Printers & scanners", "Imprimantes et scanners", "printer, scanner, print, imprimante, imprimer"),
    p("ms-settings:mousetouchpad", "Mouse", "Souris", "mouse, cursor speed, scroll, pointeur, défilement, vitesse"),
    p("ms-settings:devices-touchpad", "Touchpad", "Pavé tactile", "touchpad, trackpad, gestures, gestes"),
    p("ms-settings:typing", "Typing", "Saisie", "keyboard, autocorrect, spelling, clavier, correction, orthographe"),
    p("ms-settings:autoplay", "AutoPlay", "Exécution automatique", "autoplay, usb, exécution automatique"),
    p("ms-settings:usb", "USB", "USB", "usb, devices, appareils"),
    p("ms-settings:network-status", "Network & internet", "Réseau et Internet", "network, internet, connection, réseau, connexion"),
    p("ms-settings:network-wifi", "Wi-Fi", "Wi-Fi", "wifi, wireless, wlan, sans fil, réseau"),
    p("ms-settings:network-ethernet", "Ethernet", "Ethernet", "ethernet, cable, lan, câble"),
    p("ms-settings:network-vpn", "VPN", "VPN", "vpn, private network, réseau privé"),
    p("ms-settings:network-proxy", "Proxy", "Proxy", "proxy, network, réseau"),
    p("ms-settings:network-mobilehotspot", "Mobile hotspot", "Point d'accès sans fil mobile", "hotspot, share connection, partage de connexion, tethering"),
    p("ms-settings:network-airplanemode", "Airplane mode", "Mode avion", "airplane, flight, avion"),
    p("ms-settings:personalization", "Personalization", "Personnalisation", "personalize, look, apparence, personnaliser"),
    p("ms-settings:personalization-background", "Background", "Arrière-plan", "wallpaper, desktop background, fond d'écran, image du bureau"),
    p("ms-settings:colors", "Colors", "Couleurs", "dark mode, light mode, accent color, theme, mode sombre, mode clair, couleur d'accentuation, thème"),
    p("ms-settings:themes", "Themes", "Thèmes", "theme, icons, desktop icons, thème, icônes du bureau"),
    p("ms-settings:lockscreen", "Lock screen", "Écran de verrouillage", "lock, verrouillage"),
    p("ms-settings:personalization-start", "Start", "Démarrer", "start menu, menu démarrer"),
    p("ms-settings:taskbar", "Taskbar", "Barre des tâches", "taskbar, tray, system tray, barre des tâches, zone de notification"),
    p("ms-settings:fonts", "Fonts", "Polices", "fonts, typeface, polices de caractères"),
    p(
        "ms-settings:appsfeatures",
        "Installed apps",
        "Applications installées",
        "uninstall, programs, apps, remove, désinstaller, programmes, applications, supprimer",
    ),
    p("ms-settings:defaultapps", "Default apps", "Applications par défaut", "default browser, open with, navigateur par défaut, ouvrir avec"),
    p("ms-settings:startupapps", "Startup apps", "Applications de démarrage", "startup, launch at startup, démarrage, lancement"),
    p("ms-settings:optionalfeatures", "Optional features", "Fonctionnalités facultatives", "features, fonctionnalités"),
    p("ms-settings:yourinfo", "Your info", "Vos informations", "account, profile picture, compte, photo de profil"),
    p(
        "ms-settings:signinoptions",
        "Sign-in options",
        "Options de connexion",
        "password, pin, windows hello, fingerprint, face, mot de passe, empreinte, visage",
    ),
    p("ms-settings:emailandaccounts", "Email & accounts", "E-mail et comptes", "email, accounts, mail, comptes"),
    p("ms-settings:otherusers", "Other users", "Autres utilisateurs", "users, family, add user, utilisateurs, famille, ajouter un utilisateur"),
    p("ms-settings:dateandtime", "Date & time", "Date et heure", "time, clock, time zone, date, heure, horloge, fuseau horaire"),
    p("ms-settings:regionlanguage", "Language & region", "Langue et région", "language, region, keyboard layout, langue, région, disposition du clavier"),
    p("ms-settings:speech", "Speech", "Voix", "speech, voice, dictation, reconnaissance vocale, dictée"),
    p("ms-settings:gaming-gamebar", "Game Bar", "Game Bar", "xbox, game bar, capture, jeux"),
    p("ms-settings:gaming-gamemode", "Game Mode", "Mode Jeu", "game mode, gaming, jeu, jeux"),
    p("ms-settings:easeofaccess-display", "Text size", "Taille du texte", "accessibility, bigger text, accessibilité, texte plus grand"),
    p("ms-settings:easeofaccess-narrator", "Narrator", "Narrateur", "screen reader, accessibility, lecteur d'écran, accessibilité"),
    p("ms-settings:easeofaccess-magnifier", "Magnifier", "Loupe", "zoom, accessibility, loupe, accessibilité"),
    p("ms-settings:easeofaccess-highcontrast", "Contrast themes", "Thèmes de contraste", "high contrast, contraste élevé, accessibility"),
    p(
        "ms-settings:easeofaccess-keyboard",
        "Keyboard accessibility",
        "Accessibilité du clavier",
        "sticky keys, on-screen keyboard, touches rémanentes, clavier visuel",
    ),
    p("ms-settings:privacy", "Privacy & security", "Confidentialité et sécurité", "privacy, security, confidentialité, sécurité"),
    p("ms-settings:privacy-location", "Location", "Localisation", "location, gps, position, localisation"),
    p("ms-settings:privacy-webcam", "Camera permissions", "Autorisations de la caméra", "camera, webcam, caméra"),
    p("ms-settings:privacy-microphone", "Microphone permissions", "Autorisations du microphone", "microphone, mic, micro"),
    p("ms-settings:windowsdefender", "Windows Security", "Sécurité Windows", "antivirus, defender, firewall, virus, pare-feu"),
    p("ms-settings:windowsupdate", "Windows Update", "Windows Update", "update, updates, upgrade, mise à jour, mises à jour"),
    p("ms-settings:windowsupdate-history", "Update history", "Historique des mises à jour", "updates installed, historique, mises à jour installées"),
    p("ms-settings:recovery", "Recovery", "Récupération", "reset, restore, reset this pc, réinitialiser, restaurer"),
    p("ms-settings:activation", "Activation", "Activation", "product key, license, clé de produit, licence"),
    p("ms-settings:backup", "Windows Backup", "Sauvegarde Windows", "backup, sauvegarde, onedrive"),
    p("ms-settings:developers", "For developers", "Pour les développeurs", "developer mode, sudo, mode développeur"),
    p("ms-settings:troubleshoot", "Troubleshoot", "Résolution des problèmes", "fix, problems, résoudre, problèmes, dépannage"),
    p("ms-settings:powersleep", "Screen timeout", "Délai de mise en veille de l'écran", "screen off, turn off display, éteindre l'écran"),
    p("ms-settings:", "Settings", "Paramètres", "settings, control panel, paramètres, réglages, panneau de configuration"),
];

/// The words people type for each page (by its English name, `Page::en`) in the nine other languages of the suite.
/// Words shared by every language (Bluetooth, USB, VPN, Wi-Fi…) are in `PAGES` already. No little word of a language
/// stands alone here ("red", "per", "con", "met"…): it would be a keyword for the people who speak another language.
pub const MORE_WORDS: &[(&str, &[(&str, &str)])] =
    &[("es", ES), ("de", DE), ("it", IT), ("pt", PT), ("nl", NL), ("pl", PL), ("tr", TR), ("ja", JA), ("zh", ZH)];

const ES: &[(&str, &str)] = &[
    ("Display", "pantalla, brillo, resolución, escala, monitor"),
    ("Night light", "luz nocturna, luz azul, modo nocturno"),
    ("Sound", "sonido, audio, volumen, altavoces, micrófono"),
    ("Volume mixer", "mezclador de volumen, volumen de aplicaciones"),
    ("Notifications", "notificaciones, alertas, avisos"),
    ("Do not disturb", "no molestar, concentración"),
    ("Power & sleep", "energía, suspensión, ahorro de energía, inicio/apagado"),
    ("Battery", "batería, ahorro de batería"),
    ("Storage", "almacenamiento, espacio en disco, liberar espacio, sensor de almacenamiento"),
    ("Multitasking", "multitarea, escritorios virtuales, ajustar ventanas"),
    ("Clipboard", "portapapeles, copiar, pegar, historial del portapapeles"),
    ("Remote Desktop", "escritorio remoto, acceso remoto"),
    ("About this PC", "información del sistema, nombre del equipo, cambiar nombre, especificaciones, versión de windows"),
    ("Bluetooth & devices", "dispositivos, auriculares, cascos, emparejar"),
    ("Printers & scanners", "impresora, impresoras, escáner, imprimir"),
    ("Mouse", "ratón, puntero, cursor, desplazamiento"),
    ("Touchpad", "panel táctil, gestos"),
    ("Typing", "teclado, escritura, autocorrección, ortografía"),
    ("AutoPlay", "reproducción automática"),
    ("USB", "dispositivos usb, memoria usb, pendrive"),
    ("Network & internet", "redes, conexión, internet"),
    ("Wi-Fi", "inalámbrica, conexión inalámbrica"),
    ("Ethernet", "conexión por cable, cable ethernet"),
    ("VPN", "privada virtual"),
    ("Proxy", "servidor proxy"),
    ("Mobile hotspot", "zona wifi, compartir conexión, punto de acceso, anclaje"),
    ("Airplane mode", "modo avión, avión"),
    ("Personalization", "personalización, personalizar, apariencia"),
    ("Background", "fondo de pantalla, fondo, fondo de escritorio, imagen de fondo"),
    ("Colors", "colores, modo oscuro, modo claro, tema oscuro, color de énfasis"),
    ("Themes", "temas, iconos del escritorio"),
    ("Lock screen", "pantalla de bloqueo, bloqueo"),
    ("Start", "inicio, menú inicio"),
    ("Taskbar", "barra de tareas, bandeja del sistema"),
    ("Fonts", "fuentes, tipografía, tipos de letra"),
    ("Installed apps", "desinstalar, aplicaciones instaladas, programas, quitar programas"),
    ("Default apps", "aplicaciones predeterminadas, navegador predeterminado"),
    ("Startup apps", "aplicaciones de arranque, arranque, inicio automático"),
    ("Optional features", "características opcionales, funciones opcionales"),
    ("Your info", "tu información, cuenta, foto de perfil"),
    ("Sign-in options", "contraseña, huella, huella dactilar, reconocimiento facial, inicio de sesión"),
    ("Email & accounts", "correo, correo electrónico, cuentas"),
    ("Other users", "usuarios, otros usuarios, familia, agregar usuario"),
    ("Date & time", "fecha, hora, reloj, zona horaria"),
    ("Language & region", "idioma, región, distribución del teclado"),
    ("Speech", "voz, dictado, reconocimiento de voz"),
    ("Game Bar", "barra de juegos, grabar pantalla, captura"),
    ("Game Mode", "modo de juego, juegos"),
    ("Text size", "tamaño del texto, letra más grande, accesibilidad"),
    ("Narrator", "narrador, lector de pantalla"),
    ("Magnifier", "lupa, ampliar"),
    ("Contrast themes", "alto contraste, temas de contraste"),
    ("Keyboard accessibility", "teclado en pantalla, teclas especiales, teclas persistentes"),
    ("Privacy & security", "privacidad, seguridad"),
    ("Location", "ubicación, localización"),
    ("Camera permissions", "cámara, permisos de la cámara"),
    ("Microphone permissions", "permisos del micrófono"),
    ("Windows Security", "seguridad de windows, cortafuegos, virus"),
    ("Windows Update", "actualizaciones, actualización, actualizar"),
    ("Update history", "historial de actualizaciones"),
    ("Recovery", "recuperación, restablecer, restaurar, restablecer este equipo"),
    ("Activation", "activación, clave de producto, licencia"),
    ("Windows Backup", "copia de seguridad, respaldo"),
    ("For developers", "programadores, modo de desarrollador"),
    ("Troubleshoot", "solucionar problemas, problemas, reparar"),
    ("Screen timeout", "apagar pantalla, tiempo de espera de la pantalla"),
    ("Settings", "configuración, ajustes, panel de control"),
];

const DE: &[(&str, &str)] = &[
    ("Display", "anzeige, bildschirm, helligkeit, auflösung, skalierung, monitor"),
    ("Night light", "nachtmodus, nachtlicht, blaulicht"),
    ("Sound", "ton, lautstärke, lautsprecher, mikrofon"),
    ("Volume mixer", "lautstärkemixer, lautstärke der apps"),
    ("Notifications", "benachrichtigungen, mitteilungen"),
    ("Do not disturb", "nicht stören, fokus"),
    ("Power & sleep", "energie, energiesparmodus, ruhezustand, netzbetrieb"),
    ("Battery", "akku, batterie, stromsparmodus"),
    ("Storage", "speicher, speicherplatz, festplatte, speicheroptimierung, aufräumen"),
    ("Multitasking", "virtuelle desktops, fenster andocken"),
    ("Clipboard", "zwischenablage, kopieren, einfügen"),
    ("Remote Desktop", "remotedesktop, fernzugriff"),
    ("About this PC", "info, systeminfo, gerätename, pc umbenennen, windows version"),
    ("Bluetooth & devices", "geräte, kopfhörer, koppeln, headset"),
    ("Printers & scanners", "drucker, scanner, drucken"),
    ("Mouse", "maus, mauszeiger, zeiger, scrollen"),
    ("Touchpad", "gesten"),
    ("Typing", "tastatur, eingabe, autokorrektur, rechtschreibung"),
    ("AutoPlay", "automatische wiedergabe"),
    ("USB", "usb geräte, usb stick"),
    ("Network & internet", "netzwerk, verbindung"),
    ("Wi-Fi", "wlan, drahtlos"),
    ("Ethernet", "lan kabel, kabelverbindung"),
    ("VPN", "privates netzwerk"),
    ("Proxy", "proxyserver"),
    ("Mobile hotspot", "mobiler hotspot, internetfreigabe"),
    ("Airplane mode", "flugmodus, flugzeugmodus"),
    ("Personalization", "personalisierung, anpassen, aussehen"),
    ("Background", "hintergrund, hintergrundbild, desktophintergrund"),
    ("Colors", "farben, dunkelmodus, dunkler modus, heller modus, akzentfarbe"),
    ("Themes", "designs, themen, desktopsymbole"),
    ("Lock screen", "sperrbildschirm, sperren"),
    ("Start", "startmenü"),
    ("Taskbar", "taskleiste, infobereich"),
    ("Fonts", "schriftarten, schriften"),
    ("Installed apps", "deinstallieren, installierte apps, programme, entfernen"),
    ("Default apps", "standard apps, standardbrowser"),
    ("Startup apps", "autostart"),
    ("Optional features", "optionale features, optionale funktionen"),
    ("Your info", "ihre infos, konto, profilbild"),
    ("Sign-in options", "anmeldeoptionen, passwort, kennwort, fingerabdruck, gesichtserkennung"),
    ("Email & accounts", "konten, e-mail konten"),
    ("Other users", "benutzer, andere benutzer, familie, benutzer hinzufügen"),
    ("Date & time", "datum, uhrzeit, uhr, zeitzone"),
    ("Language & region", "sprache, region, tastaturlayout"),
    ("Speech", "spracherkennung, diktat, stimme"),
    ("Game Bar", "spieleleiste, bildschirmaufnahme, aufnahme"),
    ("Game Mode", "spielmodus, spiele"),
    ("Text size", "textgröße, schriftgröße, größerer text, barrierefreiheit"),
    ("Narrator", "sprachausgabe, bildschirmleser"),
    ("Magnifier", "bildschirmlupe, lupe, vergrößern"),
    ("Contrast themes", "kontrastdesigns, hoher kontrast"),
    ("Keyboard accessibility", "bildschirmtastatur, einrastfunktion"),
    ("Privacy & security", "datenschutz, sicherheit, privatsphäre"),
    ("Location", "standort, ortung"),
    ("Camera permissions", "kamera, kamerazugriff"),
    ("Microphone permissions", "mikrofonzugriff, mikrofonberechtigung"),
    ("Windows Security", "windows sicherheit, virenschutz"),
    ("Windows Update", "aktualisieren, aktualisierung"),
    ("Update history", "updateverlauf"),
    ("Recovery", "wiederherstellung, zurücksetzen, pc zurücksetzen"),
    ("Activation", "aktivierung, produktschlüssel, lizenz"),
    ("Windows Backup", "sicherung, datensicherung"),
    ("For developers", "entwickler, entwicklermodus"),
    ("Troubleshoot", "problembehandlung, probleme beheben, reparieren"),
    ("Screen timeout", "bildschirm ausschalten, bildschirm timeout"),
    ("Settings", "einstellungen, systemsteuerung"),
];

const IT: &[(&str, &str)] = &[
    ("Display", "schermo, luminosità, risoluzione, scala, monitor"),
    ("Night light", "luce notturna, luce blu, modalità notte"),
    ("Sound", "suono, audio, volume, altoparlanti, microfono"),
    ("Volume mixer", "mixer volume, volume delle app"),
    ("Notifications", "notifiche, avvisi"),
    ("Do not disturb", "non disturbare, concentrazione"),
    ("Power & sleep", "alimentazione, sospensione, risparmio energetico"),
    ("Battery", "batteria, risparmio batteria"),
    ("Storage", "archiviazione, spazio su disco, memoria, pulizia"),
    ("Multitasking", "desktop virtuali, affiancamento"),
    ("Clipboard", "appunti, copia, incolla, cronologia appunti"),
    ("Remote Desktop", "desktop remoto, accesso remoto"),
    ("About this PC", "informazioni sul sistema, nome del pc, rinomina pc, specifiche, versione di windows"),
    ("Bluetooth & devices", "dispositivi, cuffie, auricolari, associa"),
    ("Printers & scanners", "stampante, stampanti, stampa"),
    ("Mouse", "puntatore, cursore, scorrimento"),
    ("Touchpad", "gesti"),
    ("Typing", "tastiera, digitazione, correzione automatica, ortografia"),
    ("AutoPlay", "riproduzione automatica"),
    ("USB", "chiavetta usb, dispositivi usb"),
    ("Network & internet", "rete, connessione"),
    ("Wi-Fi", "rete wireless, senza fili"),
    ("Ethernet", "cavo di rete, rete cablata"),
    ("VPN", "rete privata"),
    ("Proxy", "server proxy"),
    ("Mobile hotspot", "hotspot mobile, condivisione connessione"),
    ("Airplane mode", "modalità aereo, aereo"),
    ("Personalization", "personalizzazione, personalizza, aspetto"),
    ("Background", "sfondo, sfondo del desktop"),
    ("Colors", "colori, modalità scura, tema scuro, modalità chiara, colore principale"),
    ("Themes", "temi, icone del desktop"),
    ("Lock screen", "schermata di blocco, blocco"),
    ("Start", "menu start"),
    ("Taskbar", "barra delle applicazioni, area di notifica"),
    ("Fonts", "caratteri, tipi di carattere"),
    ("Installed apps", "disinstallare, disinstalla, app installate, programmi, rimuovi"),
    ("Default apps", "app predefinite, browser predefinito"),
    ("Startup apps", "app di avvio, avvio automatico"),
    ("Optional features", "funzionalità facoltative, funzionalità opzionali"),
    ("Your info", "informazioni personali, immagine del profilo"),
    ("Sign-in options", "opzioni di accesso, impronta digitale, riconoscimento facciale"),
    ("Email & accounts", "posta, posta elettronica"),
    ("Other users", "utenti, altri utenti, famiglia, aggiungi utente"),
    ("Date & time", "data, ora, orologio, fuso orario"),
    ("Language & region", "lingua, regione, layout tastiera"),
    ("Speech", "voce, dettatura, riconoscimento vocale"),
    ("Game Bar", "barra dei giochi, registrazione schermo"),
    ("Game Mode", "modalità gioco, giochi"),
    ("Text size", "dimensione del testo, testo più grande, accessibilità"),
    ("Narrator", "assistente vocale, lettore dello schermo"),
    ("Magnifier", "lente di ingrandimento, ingrandimento"),
    ("Contrast themes", "contrasto elevato, temi a contrasto"),
    ("Keyboard accessibility", "tastiera su schermo, tasti permanenti"),
    ("Privacy & security", "sicurezza"),
    ("Location", "posizione, localizzazione"),
    ("Camera permissions", "fotocamera, videocamera"),
    ("Microphone permissions", "autorizzazioni microfono"),
    ("Windows Security", "sicurezza di windows"),
    ("Windows Update", "aggiornamenti, aggiornamento, aggiorna"),
    ("Update history", "cronologia aggiornamenti"),
    ("Recovery", "ripristino, reimposta, reimposta pc"),
    ("Activation", "attivazione, codice prodotto, licenza"),
    ("Windows Backup", "copia di sicurezza"),
    ("For developers", "sviluppatori, modalità sviluppatore"),
    ("Troubleshoot", "risoluzione dei problemi, risolvi problemi, problemi"),
    ("Screen timeout", "spegnimento dello schermo, spegni schermo"),
    ("Settings", "impostazioni, pannello di controllo"),
];

const PT: &[(&str, &str)] = &[
    ("Display", "tela, ecrã, brilho, resolução, escala, monitor"),
    ("Night light", "luz noturna, luz azul"),
    ("Sound", "som, áudio, volume, alto-falantes, microfone"),
    ("Volume mixer", "mixer de volume, volume dos aplicativos"),
    ("Notifications", "notificações, alertas"),
    ("Do not disturb", "não incomodar, foco"),
    ("Power & sleep", "energia, suspensão, economia de energia"),
    ("Battery", "bateria, economia de bateria"),
    ("Storage", "armazenamento, espaço em disco, limpeza"),
    ("Multitasking", "multitarefa, áreas de trabalho virtuais, ajustar janelas"),
    ("Clipboard", "área de transferência, copiar, colar"),
    ("Remote Desktop", "área de trabalho remota, acesso remoto"),
    ("About this PC", "sobre, informações do sistema, nome do computador, renomear, especificações, versão do windows"),
    ("Bluetooth & devices", "dispositivos, fone de ouvido, fones, emparelhar, parear"),
    ("Printers & scanners", "impressora, impressoras, imprimir"),
    ("Mouse", "ponteiro, cursor, rolagem"),
    ("Touchpad", "gestos"),
    ("Typing", "teclado, digitação, correção automática, ortografia"),
    ("AutoPlay", "reprodução automática"),
    ("USB", "dispositivos usb, pen drive"),
    ("Network & internet", "rede, conexão"),
    ("Wi-Fi", "rede sem fio"),
    ("Ethernet", "cabo de rede, rede cabeada"),
    ("VPN", "rede privada"),
    ("Proxy", "servidor proxy"),
    ("Mobile hotspot", "ponto de acesso móvel, compartilhar conexão, roteador"),
    ("Airplane mode", "modo avião, avião"),
    ("Personalization", "personalização, personalizar, aparência"),
    ("Background", "papel de parede, plano de fundo, fundo"),
    ("Colors", "cores, modo escuro, modo claro, tema escuro, cor de destaque"),
    ("Themes", "temas, ícones da área de trabalho"),
    ("Lock screen", "tela de bloqueio, bloqueio"),
    ("Start", "iniciar, menu iniciar"),
    ("Taskbar", "barra de tarefas, bandeja do sistema"),
    ("Fonts", "fontes"),
    ("Installed apps", "desinstalar, aplicativos instalados, programas, remover"),
    ("Default apps", "aplicativos padrão, navegador padrão"),
    ("Startup apps", "inicialização, aplicativos de inicialização"),
    ("Optional features", "recursos opcionais"),
    ("Your info", "suas informações, conta, foto do perfil"),
    ("Sign-in options", "senha, opções de entrada, impressão digital, reconhecimento facial"),
    ("Email & accounts", "contas"),
    ("Other users", "usuários, outros usuários, família, adicionar usuário"),
    ("Date & time", "data, hora, relógio, fuso horário"),
    ("Language & region", "idioma, região, layout do teclado"),
    ("Speech", "voz, ditado, reconhecimento de voz"),
    ("Game Bar", "barra de jogo, gravar tela, captura"),
    ("Game Mode", "modo de jogo, jogos"),
    ("Text size", "tamanho do texto, texto maior, acessibilidade"),
    ("Narrator", "narrador, leitor de tela"),
    ("Magnifier", "lupa, ampliar"),
    ("Contrast themes", "alto contraste, temas de contraste"),
    ("Keyboard accessibility", "teclado virtual, teclas de aderência"),
    ("Privacy & security", "privacidade, segurança"),
    ("Location", "localização"),
    ("Camera permissions", "câmera, câmara"),
    ("Microphone permissions", "permissões do microfone"),
    ("Windows Security", "segurança do windows, antivírus, vírus"),
    ("Windows Update", "atualização, atualizações, atualizar"),
    ("Update history", "histórico de atualizações"),
    ("Recovery", "recuperação, restaurar, redefinir, redefinir este pc"),
    ("Activation", "ativação, chave do produto, licença"),
    ("Windows Backup", "cópia de segurança"),
    ("For developers", "desenvolvedores, modo de desenvolvedor"),
    ("Troubleshoot", "solução de problemas, problemas, resolver"),
    ("Screen timeout", "desligar tela, tempo limite da tela"),
    ("Settings", "configurações, definições, painel de controle"),
];

const NL: &[(&str, &str)] = &[
    ("Display", "beeldscherm, scherm, helderheid, resolutie, schaal"),
    ("Night light", "nachtlampje, blauw licht"),
    ("Sound", "geluid, luidsprekers, microfoon"),
    ("Volume mixer", "volumemixer"),
    ("Notifications", "meldingen"),
    ("Do not disturb", "niet storen"),
    ("Power & sleep", "energie, slaapstand, energiebeheer"),
    ("Battery", "batterij, accu, batterijbesparing"),
    ("Storage", "opslag, schijfruimte, opslaginzicht, opruimen"),
    ("Multitasking", "virtuele bureaubladen, vensters uitlijnen"),
    ("Clipboard", "klembord, kopiëren, plakken"),
    ("Remote Desktop", "extern bureaublad, bureaublad op afstand"),
    ("About this PC", "info, systeeminfo, pc naam, specificaties, windows versie"),
    ("Bluetooth & devices", "apparaten, koptelefoon, oordopjes, koppelen"),
    ("Printers & scanners", "afdrukken, printen"),
    ("Mouse", "muis, aanwijzer, scrollen"),
    ("Touchpad", "bewegingen"),
    ("Typing", "toetsenbord, typen, autocorrectie, spelling"),
    ("AutoPlay", "automatisch afspelen"),
    ("USB", "usb apparaten, usb stick"),
    ("Network & internet", "netwerk, verbinding"),
    ("Wi-Fi", "draadloos"),
    ("Ethernet", "netwerkkabel, kabel"),
    ("VPN", "privénetwerk"),
    ("Proxy", "proxyserver"),
    ("Mobile hotspot", "mobiele hotspot, verbinding delen"),
    ("Airplane mode", "vliegtuigmodus"),
    ("Personalization", "persoonlijke instellingen, personaliseren, uiterlijk"),
    ("Background", "achtergrond, bureaubladachtergrond"),
    ("Colors", "kleuren, donkere modus, lichte modus, accentkleur"),
    ("Themes", "thema's, bureaubladpictogrammen"),
    ("Lock screen", "vergrendelscherm, vergrendelen"),
    ("Start", "startmenu"),
    ("Taskbar", "taakbalk, systeemvak"),
    ("Fonts", "lettertypen, lettertype"),
    ("Installed apps", "verwijderen, geïnstalleerde apps, programma's, de-installeren"),
    ("Default apps", "standaard apps, standaardbrowser"),
    ("Startup apps", "opstarten, opstart apps"),
    ("Optional features", "optionele onderdelen, optionele functies"),
    ("Your info", "je info, profielfoto"),
    ("Sign-in options", "aanmeldingsopties, wachtwoord, pincode, vingerafdruk, gezichtsherkenning"),
    ("Email & accounts", "e-mail accounts"),
    ("Other users", "gebruikers, andere gebruikers, familie, gebruiker toevoegen"),
    ("Date & time", "datum, tijd, klok, tijdzone"),
    ("Language & region", "taal, regio, toetsenbordindeling"),
    ("Speech", "spraak, dicteren, spraakherkenning"),
    ("Game Bar", "schermopname, opnemen"),
    ("Game Mode", "spelmodus, gamen, games"),
    ("Text size", "tekstgrootte, grotere tekst, toegankelijkheid"),
    ("Narrator", "verteller, schermlezer"),
    ("Magnifier", "vergrootglas, inzoomen"),
    ("Contrast themes", "contrastthema's, hoog contrast"),
    ("Keyboard accessibility", "schermtoetsenbord, plaktoetsen"),
    ("Privacy & security", "beveiliging"),
    ("Location", "locatie"),
    ("Camera permissions", "cameratoegang"),
    ("Microphone permissions", "microfoontoegang"),
    ("Windows Security", "windows beveiliging, virusscanner"),
    ("Windows Update", "bijwerken"),
    ("Update history", "updategeschiedenis"),
    ("Recovery", "herstel, herstellen, pc opnieuw instellen"),
    ("Activation", "activering, productcode, licentie"),
    ("Windows Backup", "back-up, reservekopie"),
    ("For developers", "ontwikkelaars, ontwikkelaarsmodus"),
    ("Troubleshoot", "probleemoplossing, problemen oplossen"),
    ("Screen timeout", "scherm uitschakelen, scherm uit"),
    ("Settings", "instellingen, configuratiescherm"),
];

const PL: &[(&str, &str)] = &[
    ("Display", "ekran, jasność, rozdzielczość, skalowanie, monitor"),
    ("Night light", "oświetlenie nocne, światło niebieskie, tryb nocny"),
    ("Sound", "dźwięk, głośność, głośniki, mikrofon"),
    ("Volume mixer", "mikser głośności"),
    ("Notifications", "powiadomienia"),
    ("Do not disturb", "nie przeszkadzać, skupienie"),
    ("Power & sleep", "zasilanie, uśpienie, oszczędzanie energii"),
    ("Battery", "bateria, oszczędzanie baterii"),
    ("Storage", "pamięć, magazyn, miejsce na dysku, czyszczenie dysku"),
    ("Multitasking", "wielozadaniowość, pulpity wirtualne, przyciąganie okien"),
    ("Clipboard", "schowek, kopiuj, wklej"),
    ("Remote Desktop", "pulpit zdalny, zdalny dostęp"),
    ("About this PC", "informacje o systemie, nazwa komputera, zmień nazwę, specyfikacja, wersja windows"),
    ("Bluetooth & devices", "urządzenia, słuchawki, parowanie"),
    ("Printers & scanners", "drukarka, drukarki, skaner, drukowanie"),
    ("Mouse", "mysz, kursor, wskaźnik, przewijanie"),
    ("Touchpad", "gesty"),
    ("Typing", "klawiatura, pisanie, autokorekta, pisownia"),
    ("AutoPlay", "autoodtwarzanie"),
    ("USB", "urządzenia usb, pendrive"),
    ("Network & internet", "sieć, połączenie"),
    ("Wi-Fi", "sieć bezprzewodowa"),
    ("Ethernet", "kabel sieciowy, sieć przewodowa"),
    ("VPN", "sieć prywatna"),
    ("Proxy", "serwer proxy"),
    ("Mobile hotspot", "hotspot mobilny, udostępnianie internetu"),
    ("Airplane mode", "tryb samolotowy, samolot"),
    ("Personalization", "personalizacja, wygląd"),
    ("Background", "tapeta, tło, tło pulpitu"),
    ("Colors", "kolory, tryb ciemny, tryb jasny, kolor akcentu"),
    ("Themes", "motywy, ikony pulpitu"),
    ("Lock screen", "ekran blokady, blokada"),
    ("Start", "menu start"),
    ("Taskbar", "pasek zadań, zasobnik systemowy"),
    ("Fonts", "czcionki"),
    ("Installed apps", "odinstaluj, odinstalować, zainstalowane aplikacje, programy, usuń"),
    ("Default apps", "aplikacje domyślne, domyślna przeglądarka"),
    ("Startup apps", "uruchamianie, autostart"),
    ("Optional features", "funkcje opcjonalne"),
    ("Your info", "twoje informacje, konto, zdjęcie profilowe"),
    ("Sign-in options", "opcje logowania, logowanie, hasło, odcisk palca, rozpoznawanie twarzy"),
    ("Email & accounts", "poczta, konta"),
    ("Other users", "użytkownicy, inni użytkownicy, rodzina, dodaj użytkownika"),
    ("Date & time", "data, godzina, zegar, strefa czasowa"),
    ("Language & region", "język, region, układ klawiatury"),
    ("Speech", "mowa, dyktowanie, rozpoznawanie mowy"),
    ("Game Bar", "pasek gry, nagrywanie ekranu"),
    ("Game Mode", "tryb gry, gry"),
    ("Text size", "rozmiar tekstu, większy tekst, ułatwienia dostępu"),
    ("Narrator", "czytnik ekranu"),
    ("Magnifier", "lupa, powiększenie"),
    ("Contrast themes", "wysoki kontrast, motywy kontrastu"),
    ("Keyboard accessibility", "klawiatura ekranowa, klawisze trwałe"),
    ("Privacy & security", "prywatność, bezpieczeństwo"),
    ("Location", "lokalizacja"),
    ("Camera permissions", "kamera"),
    ("Microphone permissions", "dostęp do mikrofonu"),
    ("Windows Security", "zabezpieczenia windows, antywirus, wirusy, zapora"),
    ("Windows Update", "aktualizacje, aktualizacja, aktualizuj"),
    ("Update history", "historia aktualizacji"),
    ("Recovery", "odzyskiwanie, przywracanie, resetuj komputer"),
    ("Activation", "aktywacja, klucz produktu, licencja"),
    ("Windows Backup", "kopia zapasowa"),
    ("For developers", "deweloperzy, tryb dewelopera"),
    ("Troubleshoot", "rozwiązywanie problemów, naprawa"),
    ("Screen timeout", "wyłączanie ekranu, wygaszanie ekranu"),
    ("Settings", "ustawienia, panel sterowania"),
];

const TR: &[(&str, &str)] = &[
    ("Display", "ekran, parlaklık, çözünürlük, ölçek, monitör"),
    ("Night light", "gece ışığı, mavi ışık, gece modu"),
    ("Sound", "ses, ses düzeyi, hoparlör, mikrofon"),
    ("Volume mixer", "ses karıştırıcı, ses mikseri"),
    ("Notifications", "bildirimler, bildirim"),
    ("Do not disturb", "rahatsız etmeyin, odak"),
    ("Power & sleep", "güç, uyku, enerji tasarrufu"),
    ("Battery", "pil, batarya, pil tasarrufu"),
    ("Storage", "depolama, disk alanı, temizleme"),
    ("Multitasking", "çoklu görev, sanal masaüstleri, pencere yaslama"),
    ("Clipboard", "pano, kopyala, yapıştır"),
    ("Remote Desktop", "uzak masaüstü, uzaktan erişim"),
    ("About this PC", "hakkında, sistem bilgisi, bilgisayar adı, yeniden adlandır, sistem özellikleri, windows sürümü"),
    ("Bluetooth & devices", "cihazlar, kulaklık, eşleştir"),
    ("Printers & scanners", "yazıcı, yazıcılar, tarayıcı, yazdır"),
    ("Mouse", "fare, imleç, kaydırma"),
    ("Touchpad", "dokunmatik yüzey, hareketler"),
    ("Typing", "klavye, yazma, otomatik düzeltme, yazım denetimi"),
    ("AutoPlay", "otomatik kullan, otomatik oynatma"),
    ("USB", "usb cihazlar, usb bellek"),
    ("Network & internet", "ağ, bağlantı"),
    ("Wi-Fi", "kablosuz"),
    ("Ethernet", "kablolu ağ, ethernet kablosu"),
    ("VPN", "özel ağ"),
    ("Proxy", "proxy sunucusu"),
    ("Mobile hotspot", "mobil etkin nokta, internet paylaşımı"),
    ("Airplane mode", "uçak modu, uçuş modu"),
    ("Personalization", "kişiselleştirme, görünüm"),
    ("Background", "duvar kağıdı, arka plan, masaüstü arka planı"),
    ("Colors", "renkler, karanlık mod, koyu mod, açık mod, vurgu rengi"),
    ("Themes", "temalar, masaüstü simgeleri"),
    ("Lock screen", "kilit ekranı, kilit"),
    ("Start", "başlat, başlat menüsü"),
    ("Taskbar", "görev çubuğu, sistem tepsisi"),
    ("Fonts", "yazı tipleri, yazı tipi"),
    ("Installed apps", "program kaldır, programı kaldır, uygulama kaldır, kaldır, yüklü uygulamalar, programlar"),
    ("Default apps", "varsayılan uygulamalar, varsayılan tarayıcı"),
    ("Startup apps", "başlangıç, başlangıç uygulamaları"),
    ("Optional features", "isteğe bağlı özellikler"),
    ("Your info", "bilgileriniz, hesap, profil resmi"),
    ("Sign-in options", "oturum açma seçenekleri, şifre, parola, parmak izi, yüz tanıma"),
    ("Email & accounts", "e-posta, hesaplar"),
    ("Other users", "kullanıcılar, diğer kullanıcılar, aile, kullanıcı ekle"),
    ("Date & time", "tarih, saat, saat dilimi"),
    ("Language & region", "dil, bölge, klavye düzeni"),
    ("Speech", "konuşma, dikte, ses tanıma"),
    ("Game Bar", "oyun çubuğu, ekran kaydı"),
    ("Game Mode", "oyun modu, oyun"),
    ("Text size", "metin boyutu, büyük yazı, erişilebilirlik"),
    ("Narrator", "ekran okuyucu, anlatıcı"),
    ("Magnifier", "büyüteç, yakınlaştır"),
    ("Contrast themes", "yüksek karşıtlık, karşıtlık temaları"),
    ("Keyboard accessibility", "ekran klavyesi, yapışkan tuşlar"),
    ("Privacy & security", "gizlilik, güvenlik"),
    ("Location", "konum"),
    ("Camera permissions", "kamera"),
    ("Microphone permissions", "mikrofon izni"),
    ("Windows Security", "windows güvenliği, virüs, antivirüs, güvenlik duvarı"),
    ("Windows Update", "güncelleme, güncellemeler, güncelle"),
    ("Update history", "güncelleme geçmişi"),
    ("Recovery", "kurtarma, sıfırla, bilgisayarı sıfırla"),
    ("Activation", "etkinleştirme, ürün anahtarı, lisans"),
    ("Windows Backup", "yedekleme, yedek"),
    ("For developers", "geliştiriciler, geliştirici modu"),
    ("Troubleshoot", "sorun giderme, sorunlar, onar"),
    ("Screen timeout", "ekran zaman aşımı, ekranı kapat"),
    ("Settings", "ayarlar, denetim masası"),
];

const JA: &[(&str, &str)] = &[
    ("Display", "ディスプレイ, 画面, 明るさ, 解像度, 拡大縮小, モニター"),
    ("Night light", "夜間モード, ブルーライト"),
    ("Sound", "サウンド, 音, 音量, スピーカー, マイク"),
    ("Volume mixer", "音量ミキサー"),
    ("Notifications", "通知"),
    ("Do not disturb", "応答不可, 集中モード"),
    ("Power & sleep", "電源, スリープ, 省電力"),
    ("Battery", "バッテリー, 電池, バッテリー節約機能"),
    ("Storage", "ストレージ, ディスク容量, 空き容量, クリーンアップ"),
    ("Multitasking", "マルチタスク, 仮想デスクトップ, スナップ"),
    ("Clipboard", "クリップボード, コピー, 貼り付け"),
    ("Remote Desktop", "リモートデスクトップ"),
    ("About this PC", "バージョン情報, PCの名前, スペック, Windowsのバージョン"),
    ("Bluetooth & devices", "デバイス, イヤホン, ヘッドホン, ペアリング"),
    ("Printers & scanners", "プリンター, スキャナー, 印刷"),
    ("Mouse", "マウス, ポインター, カーソル, スクロール"),
    ("Touchpad", "タッチパッド, ジェスチャー"),
    ("Typing", "キーボード, 入力, 自動修正, スペルチェック"),
    ("AutoPlay", "自動再生"),
    ("USB", "USBメモリ, USBデバイス"),
    ("Network & internet", "ネットワーク, インターネット, 接続"),
    ("Wi-Fi", "無線LAN, ワイファイ"),
    ("Ethernet", "有線LAN, LANケーブル"),
    ("VPN", "仮想プライベートネットワーク"),
    ("Proxy", "プロキシ"),
    ("Mobile hotspot", "モバイルホットスポット, テザリング"),
    ("Airplane mode", "機内モード"),
    ("Personalization", "個人用設定, カスタマイズ"),
    ("Background", "壁紙, 背景, デスクトップの背景"),
    ("Colors", "色, ダークモード, ライトモード, アクセントカラー"),
    ("Themes", "テーマ, デスクトップアイコン"),
    ("Lock screen", "ロック画面"),
    ("Start", "スタート, スタートメニュー"),
    ("Taskbar", "タスクバー, 通知領域"),
    ("Fonts", "フォント"),
    ("Installed apps", "アンインストール, インストールされているアプリ, アプリの削除, プログラム"),
    ("Default apps", "既定のアプリ, 既定のブラウザー"),
    ("Startup apps", "スタートアップ, 自動起動"),
    ("Optional features", "オプション機能"),
    ("Your info", "ユーザーの情報, アカウント, プロフィール画像"),
    ("Sign-in options", "サインインオプション, パスワード, 指紋, 顔認証"),
    ("Email & accounts", "メール, メールアカウント"),
    ("Other users", "ユーザー, 他のユーザー, 家族, ユーザーの追加"),
    ("Date & time", "日付, 時刻, 時計, タイムゾーン"),
    ("Language & region", "言語, 地域, キーボードレイアウト"),
    ("Speech", "音声認識, 音声入力, ディクテーション"),
    ("Game Bar", "ゲームバー, 画面録画, 録画"),
    ("Game Mode", "ゲームモード, ゲーム"),
    ("Text size", "文字のサイズ, 文字を大きく, アクセシビリティ"),
    ("Narrator", "ナレーター, スクリーンリーダー, 読み上げ"),
    ("Magnifier", "拡大鏡, ズーム"),
    ("Contrast themes", "ハイコントラスト, コントラストテーマ"),
    ("Keyboard accessibility", "スクリーンキーボード, 固定キー"),
    ("Privacy & security", "プライバシー, セキュリティ"),
    ("Location", "位置情報"),
    ("Camera permissions", "カメラ"),
    ("Microphone permissions", "マイクのアクセス許可"),
    ("Windows Security", "Windowsセキュリティ, ウイルス対策, ファイアウォール"),
    ("Windows Update", "アップデート, 更新, 更新プログラム"),
    ("Update history", "更新の履歴"),
    ("Recovery", "回復, リセット, 初期化, PCをリセット"),
    ("Activation", "ライセンス認証, プロダクトキー"),
    ("Windows Backup", "バックアップ"),
    ("For developers", "開発者向け, 開発者モード"),
    ("Troubleshoot", "トラブルシューティング, 問題の解決"),
    ("Screen timeout", "画面の電源, 画面オフ"),
    ("Settings", "設定, コントロールパネル"),
];

const ZH: &[(&str, &str)] = &[
    ("Display", "屏幕, 显示, 显示器, 亮度, 分辨率, 缩放"),
    ("Night light", "夜间模式, 护眼模式, 蓝光"),
    ("Sound", "声音, 音量, 扬声器, 麦克风, 音频"),
    ("Volume mixer", "音量合成器"),
    ("Notifications", "通知"),
    ("Do not disturb", "请勿打扰, 专注"),
    ("Power & sleep", "电源, 睡眠, 节能"),
    ("Battery", "电池, 节电模式"),
    ("Storage", "存储, 磁盘空间, 清理"),
    ("Multitasking", "多任务, 虚拟桌面, 贴靠窗口"),
    ("Clipboard", "剪贴板, 复制, 粘贴"),
    ("Remote Desktop", "远程桌面"),
    ("About this PC", "关于, 系统信息, 电脑名称, 重命名, 系统版本"),
    ("Bluetooth & devices", "设备, 耳机, 蓝牙, 配对"),
    ("Printers & scanners", "打印机, 扫描仪, 打印"),
    ("Mouse", "鼠标, 指针, 光标, 滚动"),
    ("Touchpad", "触摸板, 手势"),
    ("Typing", "键盘, 输入, 自动更正, 拼写"),
    ("AutoPlay", "自动播放"),
    ("USB", "U盘, USB设备"),
    ("Network & internet", "网络, 互联网, 上网, 连接"),
    ("Wi-Fi", "无线网络, 无线"),
    ("Ethernet", "以太网, 有线网络, 网线"),
    ("VPN", "虚拟专用网络"),
    ("Proxy", "代理"),
    ("Mobile hotspot", "移动热点, 热点, 共享网络"),
    ("Airplane mode", "飞行模式"),
    ("Personalization", "个性化"),
    ("Background", "壁纸, 背景, 桌面背景"),
    ("Colors", "颜色, 深色模式, 浅色模式, 暗黑模式, 主题色"),
    ("Themes", "主题, 桌面图标"),
    ("Lock screen", "锁屏, 锁屏界面"),
    ("Start", "开始菜单"),
    ("Taskbar", "任务栏, 系统托盘"),
    ("Fonts", "字体"),
    ("Installed apps", "卸载, 卸载程序, 已安装的应用, 程序, 删除应用"),
    ("Default apps", "默认应用, 默认浏览器, 打开方式"),
    ("Startup apps", "启动应用, 开机启动, 自启动"),
    ("Optional features", "可选功能"),
    ("Your info", "你的信息, 账户, 头像"),
    ("Sign-in options", "登录选项, 密码, 指纹, 人脸识别"),
    ("Email & accounts", "电子邮件, 邮箱, 邮件账户"),
    ("Other users", "用户, 其他用户, 家庭, 添加用户"),
    ("Date & time", "日期, 时间, 时钟, 时区"),
    ("Language & region", "语言, 区域, 键盘布局"),
    ("Speech", "语音, 语音识别, 听写"),
    ("Game Bar", "游戏栏, 录屏, 截图"),
    ("Game Mode", "游戏模式, 游戏"),
    ("Text size", "文本大小, 字体大小, 放大文字, 辅助功能"),
    ("Narrator", "讲述人, 屏幕阅读器, 朗读"),
    ("Magnifier", "放大镜"),
    ("Contrast themes", "高对比度, 对比度主题"),
    ("Keyboard accessibility", "屏幕键盘, 粘滞键"),
    ("Privacy & security", "隐私, 安全, 隐私和安全性"),
    ("Location", "位置, 定位"),
    ("Camera permissions", "摄像头, 相机"),
    ("Microphone permissions", "麦克风权限"),
    ("Windows Security", "Windows安全中心, 杀毒, 病毒, 防火墙"),
    ("Windows Update", "更新, 系统更新, 升级"),
    ("Update history", "更新历史记录"),
    ("Recovery", "恢复, 重置, 重置此电脑, 还原"),
    ("Activation", "激活, 产品密钥, 许可证"),
    ("Windows Backup", "备份"),
    ("For developers", "开发者选项, 开发者模式"),
    ("Troubleshoot", "疑难解答, 故障排除, 修复"),
    ("Screen timeout", "屏幕超时, 关闭屏幕, 熄屏"),
    ("Settings", "设置, 控制面板"),
];

/// The page that opens with `uri`.
pub fn of(uri: &str) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.uri.eq_ignore_ascii_case(uri))
}

/// The settings pages that match `q` (folded), with their score; the name in the interface's language first.
pub fn search(q: &str, french: bool) -> Vec<(&'static Page, i32)> {
    let mut out = vec![];
    for page in PAGES {
        let (main, other) = if french { (page.fr, page.en) } else { (page.en, page.fr) };
        // a page's name must really match (not a few scattered letters)
        let mut best = score(q, &fold(main)).filter(|s| *s >= 500);
        if let Some(s) = score(q, &fold(other)).filter(|s| *s >= 500) {
            best = Some(best.unwrap_or(0).max(s - 40));
        }
        // its name in the interface's language, when that is neither English nor French: found like the main one
        if let Some(s) = crate::i18n_more::tr(page.en).and_then(|own| score(q, &fold(own))).filter(|s| *s >= 500) {
            best = Some(best.unwrap_or(0).max(s));
        }
        for w in page.words.split(',') {
            if let Some(s) = keyword_score(q, &fold(w.trim())) {
                best = Some(best.unwrap_or(0).max(keyword_total(s, true)));
            }
        }
        let own = plume_ui::lang::more().map(|l| l.code());
        for (lang, table) in MORE_WORDS {
            let Some((_, words)) = table.iter().find(|(en, _)| *en == page.en) else { continue };
            for w in words.split(',') {
                if let Some(s) = keyword_score(q, &fold(w.trim())) {
                    best = Some(best.unwrap_or(0).max(keyword_total(s, own == Some(*lang))));
                }
            }
        }
        if let Some(s) = best {
            out.push((page, s));
        }
    }
    out
}

/// How well `q` matches the keyword `kw` (both folded): only the whole keyword, its start or the start of one of its
/// words, or several typed words each starting one of its words. Not letters inside a word nor initials: with the
/// words of eleven languages, those send everyday words of one language to pages of another ("der" is not "screen
/// reader", "las" not "launch at startup").
pub fn keyword_score(q: &str, kw: &str) -> Option<i32> {
    let s = score(q, kw).filter(|s| *s >= 500)?;
    let q = q.trim();
    let ws: Vec<&str> = words(kw).collect();
    let starts = kw.starts_with(q) || ws.iter().any(|w| w.starts_with(q));
    let each = words(q).count() > 1 && words(q).all(|q| ws.iter().any(|w| w.starts_with(q)));
    (starts || each).then_some(s)
}

/// What a keyword match `s` is worth for its page. A keyword counts less than the page's name, except when it is typed
/// whole: then it beats a longer name it only starts ("update" is Windows Update, not Update history; "Tastatur" is
/// Typing, not "Tastatur (Barrierefreiheit)"), but not a name typed whole. A keyword of another language than the
/// launcher's counts a little less (`own`: the launcher's language, or the English and French words).
pub fn keyword_total(s: i32, own: bool) -> i32 {
    match (s == 1000, own) {
        (true, true) => 910,
        (true, false) => 900,
        (false, true) => s - 160,
        (false, false) => s - 200,
    }
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(q: &str, fr: bool) -> &'static str {
        let mut v = search(&fold(q), fr);
        v.sort_by_key(|a| std::cmp::Reverse(a.1));
        v.first().map_or("", |(p, _)| p.uri)
    }

    #[test]
    fn keywords_both_languages() {
        assert_eq!(top("wifi", false), "ms-settings:network-wifi");
        assert_eq!(top("fond d'ecran", true), "ms-settings:personalization-background");
        assert_eq!(top("wallpaper", false), "ms-settings:personalization-background");
        assert_eq!(top("dark mode", false), "ms-settings:colors");
        assert_eq!(top("mode sombre", true), "ms-settings:colors");
        assert_eq!(top("uninstall", false), "ms-settings:appsfeatures");
        assert_eq!(top("désinstaller", true), "ms-settings:appsfeatures");
        assert_eq!(top("bluetooth", false), "ms-settings:bluetooth");
        assert_eq!(top("ecran", true), "ms-settings:display");
        assert_eq!(top("son", true), "ms-settings:sound");
        assert_eq!(top("mise a jour", true), "ms-settings:windowsupdate");
    }

    #[test]
    fn every_page_is_well_formed() {
        for p in PAGES {
            assert!(p.uri.starts_with("ms-settings:"), "{}", p.uri);
            assert!(!p.en.is_empty() && !p.fr.is_empty() && !p.words.is_empty());
        }
        // a name typed in the other language still finds its page
        assert_eq!(top("display", true), "ms-settings:display");
    }

    #[test]
    fn nothing_for_noise() {
        assert!(search(&fold("qqqzzz"), false).is_empty());
        // "note" is not "Éclairage nocturne" nor "Windows Update"
        assert!(search(&fold("note"), true).is_empty(), "{:?}", search(&fold("note"), true).iter().map(|p| p.0.uri).collect::<Vec<_>>());
    }

    /// Everyday words of a language find their page, whatever the launcher's language.
    /// (A page whose name in the launcher's language is the word itself may come first: in Turkish and Japanese, the
    /// keyboard's accessibility page is called "Klavye", "キーボード". The page of the word must come right after.)
    fn finds(cases: &[(&str, &str)]) -> Vec<String> {
        let mut wrong = vec![];
        for (q, uri) in cases {
            let mut v = search(&fold(q), false);
            v.sort_by_key(|a| std::cmp::Reverse(a.1));
            let named = |p: &Page| crate::i18n_more::tr(p.en).is_some_and(|n| fold(n) == fold(q));
            let first = v.iter().position(|(p, _)| p.uri == *uri);
            let ok = first.is_some_and(|i| v[..i].iter().all(|(p, _)| named(p)));
            if !ok {
                wrong.push(format!("{q:?} -> {:?}, not {uri}", v.iter().take(3).map(|(p, _)| p.uri).collect::<Vec<_>>()));
            }
        }
        wrong
    }

    /// Both checks of a language: its everyday words find their page, and no noise (below).
    fn check(lang: &str, cases: &[(&str, &str)]) {
        let mut wrong = finds(cases);
        wrong.extend(no_noise(lang));
        assert!(wrong.is_empty(), "{lang}: {wrong:#?}");
    }

    /// The keywords of a page, with their language ("en" and "fr" share one list, so they count as both).
    fn keywords_of(page: &Page) -> Vec<(&'static str, String)> {
        let mut out = vec![];
        for w in page.words.split(',') {
            out.push(("en", fold(w.trim())));
            out.push(("fr", fold(w.trim())));
        }
        for (lang, table) in MORE_WORDS {
            for (_, words) in table.iter().filter(|(en, _)| *en == page.en) {
                out.extend(words.split(',').map(|w| (*lang, fold(w.trim()))));
            }
        }
        out
    }

    /// Every page has its words in each of the nine languages, and every word list belongs to a page.
    #[test]
    fn more_words_cover_every_page() {
        assert_eq!(MORE_WORDS.iter().map(|(l, _)| *l).collect::<Vec<_>>(), ["es", "de", "it", "pt", "nl", "pl", "tr", "ja", "zh"]);
        for (lang, table) in MORE_WORDS {
            for page in PAGES {
                let n = table.iter().filter(|(en, _)| *en == page.en).count();
                assert_eq!(n, 1, "{lang}: {} has {n} word lists", page.en);
            }
            assert_eq!(table.len(), PAGES.len(), "{lang}: a word list for a page that does not exist");
            for (en, words) in table.iter() {
                assert!(words.split(',').all(|w| !w.trim().is_empty()), "{lang} {en}: an empty word");
            }
        }
    }

    /// A keyword typed whole finds its page before a page whose longer name it only starts.
    #[test]
    fn whole_keyword_beats_a_longer_name() {
        // "Update history" starts with "update", "Keyboard accessibility" with "keyboard"
        assert_eq!(top("update", false), "ms-settings:windowsupdate");
        assert_eq!(top("keyboard", false), "ms-settings:typing");
        // the name typed whole still comes first
        assert_eq!(top("update history", false), "ms-settings:windowsupdate-history");
        assert_eq!(top("keyboard accessibility", false), "ms-settings:easeofaccess-keyboard");
    }

    /// The tests of the languages again, with the launcher in each of the eleven languages (its page names are found
    /// too then): the test program runs itself once per language (the language is chosen once per program).
    #[test]
    fn every_interface_language() {
        if std::env::var_os("PLUME_LAUNCHER_PAGES_CHILD").is_some() {
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let mut wrong = vec![];
        for lang in ["en", "fr", "es", "de", "it", "pt", "nl", "pl", "tr", "ja", "zh"] {
            let out = std::process::Command::new(&exe)
                .args(["pages::tests::", "--test-threads=1"])
                .env("PLUME_SUITE_LANG", lang)
                .env("PLUME_LAUNCHER_PAGES_CHILD", "1")
                .output()
                .unwrap();
            if !out.status.success() {
                wrong.push(format!("launcher in {lang}:\n{}", String::from_utf8_lossy(&out.stdout)));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A keyword is found from its start or the start of one of its words, not by letters inside a word or initials.
    #[test]
    fn keywords_from_the_start_of_a_word() {
        assert!(keyword_score("reader", "screen reader").is_some());
        assert!(keyword_score("scr rea", "screen reader").is_some());
        assert!(keyword_score("screen", "screen reader").is_some());
        assert_eq!(keyword_score("der", "screen reader"), None);
        assert_eq!(keyword_score("las", "launch at startup"), None);
        assert_eq!(keyword_score("een", "screen"), None);
    }

    /// Everyday words that have nothing to do with Windows' settings, in each language.
    #[rustfmt::skip]
    const COMMON: &[(&str, &[&str])] = &[
        ("en", &["the", "and", "with", "from", "they", "what", "red", "house", "water", "dog", "car", "love", "money", "work", "good", "door", "bread", "all"]),
        ("fr", &["les", "des", "une", "avec", "pour", "dans", "chien", "chat", "maison", "pain", "rouge", "voiture", "travail", "bonjour", "merci", "porte", "ami"]),
        ("es", &["los", "las", "una", "con", "para", "pero", "casa", "perro", "gato", "agua", "rojo", "coche", "trabajo", "hola", "gracias", "mesa", "amigo", "son"]),
        ("de", &["der", "die", "das", "und", "mit", "nicht", "haus", "hund", "katze", "wasser", "rot", "auto", "arbeit", "brot", "danke", "tür", "tisch", "gut", "tag"]),
        ("it", &["che", "per", "non", "una", "casa", "cane", "gatto", "acqua", "rosso", "macchina", "lavoro", "pane", "grazie", "porta", "tavolo", "amico", "ciao"]),
        ("pt", &["não", "uma", "com", "para", "casa", "cachorro", "gato", "água", "vermelho", "carro", "trabalho", "pão", "obrigado", "porta", "mesa", "olá", "bom"]),
        ("nl", &["het", "een", "niet", "met", "voor", "huis", "hond", "kat", "water", "rood", "auto", "werk", "brood", "dank", "deur", "tafel", "vriend", "goed", "dag"]),
        ("pl", &["nie", "jest", "się", "dom", "pies", "kot", "woda", "czerwony", "samochód", "praca", "chleb", "dziękuję", "drzwi", "stół", "dobry", "dzień", "tak"]),
        ("tr", &["bir", "için", "değil", "köpek", "kedi", "kırmızı", "araba", "ekmek", "teşekkürler", "kapı", "masa", "arkadaş", "iyi", "gün", "merhaba", "ev"]),
        ("ja", &["今日", "ありがとう", "猫", "犬", "水", "赤", "車", "仕事", "パン", "学校", "友達", "電車", "天気", "映画", "こんにちは"]),
        ("zh", &["你好", "今天", "谢谢", "猫", "狗", "水", "红色", "汽车", "工作", "面包", "学校", "朋友", "天气", "电影", "吃饭"]),
    ];

    /// No keyword of one language sends an everyday word of another language to a page. Allowed: the page's name
    /// matches (names are not keywords), a keyword of the word's own language, or the word starts a longer word of a
    /// keyword (the results come as one types: "pan" on the way to "pantalla").
    fn no_noise(lang: &str) -> Vec<String> {
        let words = COMMON.iter().find(|c| c.0 == lang).map(|c| c.1).unwrap_or_default();
        let mut wrong = vec![];
        for w in words {
            let fw = fold(w);
            for (page, _) in search(&fw, false) {
                let own = crate::i18n_more::tr(page.en).unwrap_or(page.en);
                let by_name = [page.en, page.fr, own].iter().any(|n| score(&fw, &fold(n)).is_some_and(|s| s >= 500));
                let ok = by_name
                    || keywords_of(page).iter().any(|(l, kw)| {
                        (*l == lang && score(&fw, kw).is_some_and(|s| s >= 500))
                            || kw.split(|c: char| !c.is_alphanumeric()).any(|k| k.len() > fw.len() && k.starts_with(&fw))
                    });
                if !ok {
                    let by: Vec<_> = keywords_of(page).into_iter().filter(|(_, kw)| score(&fw, kw).is_some_and(|s| s >= 500)).collect();
                    wrong.push(format!("{lang} {w:?} -> {} by {by:?}", page.uri));
                }
            }
        }
        wrong
    }

    #[test]
    fn lang_es() {
        check(
            "es",
            &[
                ("fondo de pantalla", "ms-settings:personalization-background"),
                ("brillo", "ms-settings:display"),
                ("impresora", "ms-settings:printers"),
                ("desinstalar", "ms-settings:appsfeatures"),
                ("contraseña", "ms-settings:signinoptions"),
                ("actualizaciones", "ms-settings:windowsupdate"),
                ("modo oscuro", "ms-settings:colors"),
                ("auriculares", "ms-settings:bluetooth"),
                ("teclado", "ms-settings:typing"),
                ("ratón", "ms-settings:mousetouchpad"),
                ("idioma", "ms-settings:regionlanguage"),
                ("batería", "ms-settings:batterysaver"),
            ],
        );
    }

    #[test]
    fn lang_de() {
        check(
            "de",
            &[
                ("Hintergrundbild", "ms-settings:personalization-background"),
                ("Helligkeit", "ms-settings:display"),
                ("Drucker", "ms-settings:printers"),
                ("deinstallieren", "ms-settings:appsfeatures"),
                ("Passwort", "ms-settings:signinoptions"),
                ("Dunkelmodus", "ms-settings:colors"),
                ("Kopfhörer", "ms-settings:bluetooth"),
                ("Tastatur", "ms-settings:typing"),
                ("Lautstärke", "ms-settings:sound"),
                ("Sprache", "ms-settings:regionlanguage"),
                ("Akku", "ms-settings:batterysaver"),
                ("Maus", "ms-settings:mousetouchpad"),
            ],
        );
    }

    #[test]
    fn lang_it() {
        check(
            "it",
            &[
                ("sfondo", "ms-settings:personalization-background"),
                ("luminosità", "ms-settings:display"),
                ("stampante", "ms-settings:printers"),
                ("disinstallare", "ms-settings:appsfeatures"),
                ("modalità scura", "ms-settings:colors"),
                ("cuffie", "ms-settings:bluetooth"),
                ("tastiera", "ms-settings:typing"),
                ("aggiornamenti", "ms-settings:windowsupdate"),
                ("lingua", "ms-settings:regionlanguage"),
                ("batteria", "ms-settings:batterysaver"),
                ("altoparlanti", "ms-settings:sound"),
            ],
        );
    }

    #[test]
    fn lang_pt() {
        check(
            "pt",
            &[
                ("papel de parede", "ms-settings:personalization-background"),
                ("brilho", "ms-settings:display"),
                ("impressora", "ms-settings:printers"),
                ("desinstalar", "ms-settings:appsfeatures"),
                ("senha", "ms-settings:signinoptions"),
                ("modo escuro", "ms-settings:colors"),
                ("fone de ouvido", "ms-settings:bluetooth"),
                ("teclado", "ms-settings:typing"),
                ("atualização", "ms-settings:windowsupdate"),
                ("idioma", "ms-settings:regionlanguage"),
                ("bateria", "ms-settings:batterysaver"),
            ],
        );
    }

    #[test]
    fn lang_nl() {
        check(
            "nl",
            &[
                ("bureaubladachtergrond", "ms-settings:personalization-background"),
                ("helderheid", "ms-settings:display"),
                ("afdrukken", "ms-settings:printers"),
                ("verwijderen", "ms-settings:appsfeatures"),
                ("wachtwoord", "ms-settings:signinoptions"),
                ("donkere modus", "ms-settings:colors"),
                ("koptelefoon", "ms-settings:bluetooth"),
                ("toetsenbord", "ms-settings:typing"),
                ("bijwerken", "ms-settings:windowsupdate"),
                ("taal", "ms-settings:regionlanguage"),
                ("accu", "ms-settings:batterysaver"),
                ("muis", "ms-settings:mousetouchpad"),
            ],
        );
    }

    #[test]
    fn lang_pl() {
        check(
            "pl",
            &[
                ("tapeta", "ms-settings:personalization-background"),
                ("jasność", "ms-settings:display"),
                ("drukarka", "ms-settings:printers"),
                ("odinstaluj", "ms-settings:appsfeatures"),
                ("hasło", "ms-settings:signinoptions"),
                ("tryb ciemny", "ms-settings:colors"),
                ("słuchawki", "ms-settings:bluetooth"),
                ("klawiatura", "ms-settings:typing"),
                ("aktualizacje", "ms-settings:windowsupdate"),
                ("język", "ms-settings:regionlanguage"),
                ("bateria", "ms-settings:batterysaver"),
                ("mysz", "ms-settings:mousetouchpad"),
            ],
        );
    }

    #[test]
    fn lang_tr() {
        check(
            "tr",
            &[
                ("duvar kağıdı", "ms-settings:personalization-background"),
                ("parlaklık", "ms-settings:display"),
                ("yazıcı", "ms-settings:printers"),
                ("program kaldır", "ms-settings:appsfeatures"),
                ("şifre", "ms-settings:signinoptions"),
                ("karanlık mod", "ms-settings:colors"),
                ("kulaklık", "ms-settings:bluetooth"),
                ("klavye", "ms-settings:typing"),
                ("güncelleme", "ms-settings:windowsupdate"),
                ("dil", "ms-settings:regionlanguage"),
                ("pil", "ms-settings:batterysaver"),
                ("fare", "ms-settings:mousetouchpad"),
            ],
        );
    }

    #[test]
    fn lang_ja() {
        check(
            "ja",
            &[
                ("壁紙", "ms-settings:personalization-background"),
                ("明るさ", "ms-settings:display"),
                ("プリンター", "ms-settings:printers"),
                ("アンインストール", "ms-settings:appsfeatures"),
                ("パスワード", "ms-settings:signinoptions"),
                ("ダークモード", "ms-settings:colors"),
                ("イヤホン", "ms-settings:bluetooth"),
                ("キーボード", "ms-settings:typing"),
                ("アップデート", "ms-settings:windowsupdate"),
                ("言語", "ms-settings:regionlanguage"),
                ("バッテリー", "ms-settings:batterysaver"),
                ("マウス", "ms-settings:mousetouchpad"),
            ],
        );
    }

    #[test]
    fn lang_zh() {
        check(
            "zh",
            &[
                ("壁纸", "ms-settings:personalization-background"),
                ("亮度", "ms-settings:display"),
                ("打印机", "ms-settings:printers"),
                ("卸载", "ms-settings:appsfeatures"),
                ("密码", "ms-settings:signinoptions"),
                ("深色模式", "ms-settings:colors"),
                ("耳机", "ms-settings:bluetooth"),
                ("键盘", "ms-settings:typing"),
                ("更新", "ms-settings:windowsupdate"),
                ("语言", "ms-settings:regionlanguage"),
                ("电池", "ms-settings:batterysaver"),
                ("鼠标", "ms-settings:mousetouchpad"),
            ],
        );
    }

    /// English and French everyday words are not sent to a page by the keywords of the other languages either.
    #[test]
    fn lang_en_fr_no_noise() {
        let mut wrong = no_noise("en");
        wrong.extend(no_noise("fr"));
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
