//! The texts of Plume Viewer, in English and French. The language is the one chosen in Plume, otherwise Windows'.

pub struct Strings {
    pub title: &'static str,
    pub hero: &'static str,
    pub sub: &'static str,
    pub your_id: &'static str,
    pub code: &'static str,
    pub new_code: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub scan: &'static str,
    pub ready: &'static str,
    pub connecting: &'static str,
    pub offline: &'static str,
    pub locked: &'static str,
    pub password: &'static str,
    pub password_sub: &'static str,
    pub password_on: &'static str,
    pub set_password: &'static str,
    pub change: &'static str,
    pub remove: &'static str,
    pub save: &'static str,
    pub cancel: &'static str,
    pub password_hint: &'static str,
    pub too_short: &'static str,
    pub password_saved: &'static str,
    pub password_removed: &'static str,
    pub autostart: &'static str,
    pub autostart_sub: &'static str,
    pub other: &'static str,
    pub other_sub: &'static str,
    pub fw_title: &'static str,
    pub fw_sub: &'static str,
    pub fw_allow: &'static str,
    pub fw_done: &'static str,
    pub fw_failed: &'static str,
    pub open_viewer: &'static str,
    pub asks: &'static str,
    pub asks_sub: &'static str,
    pub allow: &'static str,
    pub refuse: &'static str,
    pub controlled: &'static str,
    pub linking: &'static str,
    pub disconnect: &'static str,
    pub ended: &'static str,
    pub tray_open: &'static str,
    pub tray_quit: &'static str,
    pub tray_tip: &'static str,
}

const EN: Strings = Strings {
    title: "Plume Viewer",
    hero: "Control this PC from your phone",
    sub: "Scan the code with the phone's camera, or type the ID and the code on {site}.",
    your_id: "Your ID",
    code: "One-time code",
    new_code: "New code",
    copy: "Copy",
    copied: "Copied",
    scan: "Scan to connect",
    ready: "Ready",
    connecting: "Connecting…",
    offline: "Offline",
    locked: "Wrong codes were tried: that device is blocked for a few minutes",
    password: "Permanent password",
    password_sub: "For your own devices: connect without anyone at this PC accepting.",
    password_on: "On: your devices can connect with it while Plume Viewer runs.",
    set_password: "Set a password",
    change: "Change",
    remove: "Remove",
    save: "Save",
    cancel: "Cancel",
    password_hint: "At least 8 characters",
    too_short: "The password needs at least 8 characters.",
    password_saved: "Password saved",
    password_removed: "Password removed",
    autostart: "Start with Windows",
    autostart_sub: "In the background, so the PC can be reached with its password.",
    other: "Control another PC",
    other_sub: "Opens the viewer in your browser: type the ID and the code of the other PC.",
    fw_title: "Phones on this Wi-Fi can't reach this PC yet",
    fw_sub: "Windows Firewall blocks Plume Viewer on this network. Allow it once: Windows asks you to confirm.",
    fw_allow: "Allow",
    fw_done: "Phones on this network can now connect.",
    fw_failed: "Not allowed: Windows Firewall still blocks Plume Viewer.",
    open_viewer: "Open the viewer",
    asks: "{name} wants to control this PC",
    asks_sub: "It will see your screen and use your mouse and keyboard. Only allow someone you know.",
    allow: "Allow",
    refuse: "Refuse",
    controlled: "{name} is controlling this PC",
    linking: "{name} is connecting…",
    disconnect: "Disconnect",
    ended: "The session ended",
    tray_open: "Open Plume Viewer",
    tray_quit: "Quit",
    tray_tip: "Plume Viewer: ID {id}",
};

const FR: Strings = Strings {
    title: "Plume Viewer",
    hero: "Contrôlez ce PC depuis votre téléphone",
    sub: "Scannez le code avec l'appareil photo du téléphone, ou tapez l'ID et le code sur {site}.",
    your_id: "Votre ID",
    code: "Code à usage unique",
    new_code: "Nouveau code",
    copy: "Copier",
    copied: "Copié",
    scan: "Scanner pour se connecter",
    ready: "Prêt",
    connecting: "Connexion…",
    offline: "Hors ligne",
    locked: "Des codes faux ont été essayés : cet appareil est bloqué quelques minutes",
    password: "Mot de passe permanent",
    password_sub: "Pour vos propres appareils : se connecter sans que personne n'accepte devant ce PC.",
    password_on: "Activé : vos appareils peuvent se connecter avec lui tant que Plume Viewer tourne.",
    set_password: "Définir un mot de passe",
    change: "Changer",
    remove: "Retirer",
    save: "Enregistrer",
    cancel: "Annuler",
    password_hint: "Au moins 8 caractères",
    too_short: "Le mot de passe doit faire au moins 8 caractères.",
    password_saved: "Mot de passe enregistré",
    password_removed: "Mot de passe retiré",
    autostart: "Démarrer avec Windows",
    autostart_sub: "En arrière-plan, pour joindre le PC avec son mot de passe.",
    other: "Contrôler un autre PC",
    other_sub: "Ouvre le viewer dans votre navigateur : tapez l'ID et le code de l'autre PC.",
    fw_title: "Les téléphones de ce Wi-Fi ne peuvent pas encore joindre ce PC",
    fw_sub: "Le pare-feu de Windows bloque Plume Viewer sur ce réseau. Autorisez-le une fois : Windows vous demande de confirmer.",
    fw_allow: "Autoriser",
    fw_done: "Les téléphones de ce réseau peuvent maintenant se connecter.",
    fw_failed: "Pas autorisé : le pare-feu de Windows bloque toujours Plume Viewer.",
    open_viewer: "Ouvrir le viewer",
    asks: "{name} veut contrôler ce PC",
    asks_sub: "Cet appareil verra votre écran et utilisera votre souris et votre clavier. N'acceptez que quelqu'un que vous connaissez.",
    allow: "Autoriser",
    refuse: "Refuser",
    controlled: "{name} contrôle ce PC",
    linking: "{name} se connecte…",
    disconnect: "Déconnecter",
    ended: "La session est terminée",
    tray_open: "Ouvrir Plume Viewer",
    tray_quit: "Quitter",
    tray_tip: "Plume Viewer : ID {id}",
};

pub fn french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

pub fn strings(fr: bool) -> &'static Strings {
    // (another language than English and French: plume-ui `lang`, the generated `i18n_more`)
    if let Some(s) = crate::i18n_more::strings() {
        return s;
    }
    if fr { &FR } else { &EN }
}

/// A text that is not in `Strings` (whose other languages are generated): it carries its eleven languages itself, the nine
/// after English and French in the order of plume-ui's list (Español, Deutsch, Italiano, Português, Nederlands, Polski,
/// Türkçe, 日本語, 简体中文).
fn each(en: &'static str, fr: &'static str, more: [&'static str; 9]) -> &'static str {
    match plume_ui::lang::more() {
        Some(l) => more.get((l as usize).wrapping_sub(2)).copied().unwrap_or(en),
        None if french() => fr,
        None => en,
    }
}

/// The three steps to connect: what to do, and a word on it ({site}: the page to open).
pub fn steps() -> [(&'static str, &'static str); 3] {
    [
        (
            each(
                "Scan the code",
                "Scannez le code",
                [
                    "Escanea el código",
                    "Code scannen",
                    "Scansiona il codice",
                    "Leia o código",
                    "Scan de code",
                    "Zeskanuj kod",
                    "Kodu tarayın",
                    "コードを読み取る",
                    "扫描二维码",
                ],
            ),
            each(
                "With the phone's camera. Or open {site}.",
                "Avec l'appareil photo du téléphone. Ou ouvrez {site}.",
                [
                    "Con la cámara del teléfono. O abre {site}.",
                    "Mit der Kamera des Handys. Oder {site} öffnen.",
                    "Con la fotocamera del telefono. Oppure apri {site}.",
                    "Com a câmera do celular. Ou abra {site}.",
                    "Met de camera van de telefoon. Of open {site}.",
                    "Aparatem telefonu. Albo otwórz {site}.",
                    "Telefonun kamerasıyla. Ya da {site} adresini açın.",
                    "スマートフォンのカメラで。または {site} を開きます。",
                    "用手机相机扫描，或打开 {site}。",
                ],
            ),
        ),
        (
            each(
                "Type the ID and the code",
                "Tapez l'ID et le code",
                [
                    "Escribe el ID y el código",
                    "ID und Code eingeben",
                    "Scrivi l'ID e il codice",
                    "Digite o ID e o código",
                    "Typ de ID en de code",
                    "Wpisz identyfikator i kod",
                    "Kimliği ve kodu yazın",
                    "IDとコードを入力",
                    "输入 ID 和验证码",
                ],
            ),
            each(
                "Not needed when the code was scanned.",
                "Inutile si le code a été scanné.",
                [
                    "No hace falta si escaneaste el código.",
                    "Nicht nötig, wenn der Code gescannt wurde.",
                    "Non serve se hai scansionato il codice.",
                    "Não é preciso se o código foi lido.",
                    "Niet nodig als de code is gescand.",
                    "Zbędne, jeśli kod został zeskanowany.",
                    "Kod tarandıysa gerekmez.",
                    "コードを読み取った場合は不要です。",
                    "已扫描二维码则无需输入。",
                ],
            ),
        ),
        (
            each(
                "Allow it on this PC",
                "Acceptez sur ce PC",
                [
                    "Permítelo en este PC",
                    "Auf diesem PC zulassen",
                    "Consenti su questo PC",
                    "Permita neste PC",
                    "Sta het toe op deze pc",
                    "Zezwól na tym komputerze",
                    "Bu bilgisayarda izin verin",
                    "このPCで許可する",
                    "在这台电脑上允许",
                ],
            ),
            each(
                "Nobody sees the screen before you accept.",
                "Personne ne voit l'écran avant votre accord.",
                [
                    "Nadie ve la pantalla antes de que aceptes.",
                    "Niemand sieht den Bildschirm, bevor Sie zustimmen.",
                    "Nessuno vede lo schermo prima del tuo sì.",
                    "Ninguém vê a tela antes de você aceitar.",
                    "Niemand ziet het scherm voor je akkoord gaat.",
                    "Nikt nie zobaczy ekranu przed twoją zgodą.",
                    "Siz kabul etmeden kimse ekranı görmez.",
                    "許可するまで画面は誰にも見えません。",
                    "在你同意之前，没有人能看到屏幕。",
                ],
            ),
        ),
    ]
}

pub fn how_to() -> &'static str {
    each(
        "How to connect",
        "Comment se connecter",
        [
            "Cómo conectarse",
            "So verbinden Sie sich",
            "Come collegarsi",
            "Como conectar",
            "Zo maak je verbinding",
            "Jak się połączyć",
            "Nasıl bağlanılır",
            "接続方法",
            "如何连接",
        ],
    )
}

pub fn copy_link() -> &'static str {
    each(
        "Copy the link",
        "Copier le lien",
        [
            "Copiar el enlace",
            "Link kopieren",
            "Copia il link",
            "Copiar o link",
            "Link kopiëren",
            "Kopiuj link",
            "Bağlantıyı kopyala",
            "リンクをコピー",
            "复制链接",
        ],
    )
}

pub fn copy_link_sub() -> &'static str {
    each(
        "The ID and the code in one link, for your own device.",
        "L'ID et le code dans un seul lien, pour votre appareil.",
        [
            "El ID y el código en un enlace, para tu dispositivo.",
            "ID und Code in einem Link, für Ihr eigenes Gerät.",
            "ID e codice in un solo link, per il tuo dispositivo.",
            "O ID e o código em um link, para o seu aparelho.",
            "De ID en de code in één link, voor je eigen apparaat.",
            "Identyfikator i kod w jednym linku, na twoje urządzenie.",
            "Kimlik ve kod tek bağlantıda, kendi cihazınız için.",
            "IDとコードを1つのリンクに。自分の端末用です。",
            "ID 和验证码合为一个链接，供你自己的设备使用。",
        ],
    )
}

pub fn last_connections() -> &'static str {
    each(
        "Last connections",
        "Dernières connexions",
        [
            "Últimas conexiones",
            "Letzte Verbindungen",
            "Ultime connessioni",
            "Últimas conexões",
            "Laatste verbindingen",
            "Ostatnie połączenia",
            "Son bağlantılar",
            "最近の接続",
            "最近的连接",
        ],
    )
}

/// The switch that lets a connected device use the clipboard without this PC asking.
pub fn clip() -> &'static str {
    each(
        "Share the clipboard",
        "Partager le presse-papiers",
        [
            "Compartir el portapapeles",
            "Zwischenablage teilen",
            "Condividi gli appunti",
            "Compartilhar a área de transferência",
            "Klembord delen",
            "Wspólny schowek",
            "Panoyu paylaş",
            "クリップボードを共有",
            "共享剪贴板",
        ],
    )
}

pub fn clip_sub() -> &'static str {
    each(
        "The connected device can read and replace the copied text. Off: this PC asks first.",
        "L'appareil connecté peut lire et remplacer le texte copié. Désactivé : ce PC demande d'abord.",
        [
            "El dispositivo conectado puede leer y reemplazar el texto copiado. Desactivado: este PC pregunta antes.",
            "Das verbundene Gerät kann den kopierten Text lesen und ersetzen. Aus: Dieser PC fragt zuerst.",
            "Il dispositivo collegato può leggere e sostituire il testo copiato. Disattivato: prima chiede questo PC.",
            "O aparelho conectado pode ler e trocar o texto copiado. Desativado: este PC pergunta antes.",
            "Het verbonden apparaat kan de gekopieerde tekst lezen en vervangen. Uit: deze pc vraagt het eerst.",
            "Połączone urządzenie może czytać i zastępować skopiowany tekst. Wyłączone: ten komputer najpierw pyta.",
            "Bağlı cihaz kopyalanan metni okuyup değiştirebilir. Kapalı: önce bu bilgisayar sorar.",
            "接続中の端末がコピーした文字を読み書きできます。オフの場合は、先にこのPCで確認します。",
            "已连接的设备可以读取和替换复制的文字。关闭时，这台电脑会先询问。",
        ],
    )
}

/// The question to the person at the PC ({name}: the connected device).
pub fn clip_ask() -> &'static str {
    each(
        "{name} wants to use this PC's clipboard",
        "{name} veut utiliser le presse-papiers de ce PC",
        [
            "{name} quiere usar el portapapeles de este PC",
            "{name} möchte die Zwischenablage dieses PCs verwenden",
            "{name} vuole usare gli appunti di questo PC",
            "{name} quer usar a área de transferência deste PC",
            "{name} wil het klembord van deze pc gebruiken",
            "{name} chce użyć schowka tego komputera",
            "{name} bu bilgisayarın panosunu kullanmak istiyor",
            "{name} がこのPCのクリップボードを使おうとしています",
            "{name} 想使用这台电脑的剪贴板",
        ],
    )
}

pub fn clip_ask_sub() -> &'static str {
    each(
        "It can then read the text you copy here and put its own in its place, until this session ends.",
        "Il pourra lire le texte que vous copiez ici et mettre le sien à la place, jusqu'à la fin de cette session.",
        [
            "Podrá leer el texto que copies aquí y poner el suyo en su lugar, hasta que termine esta sesión.",
            "Es kann dann bis zum Ende dieser Sitzung den hier kopierten Text lesen und durch eigenen ersetzen.",
            "Potrà leggere il testo che copi qui e mettere il suo al suo posto, fino alla fine di questa sessione.",
            "Ele poderá ler o texto que você copiar aqui e pôr o dele no lugar, até o fim desta sessão.",
            "Het kan dan de tekst lezen die je hier kopieert en die vervangen, tot het einde van deze sessie.",
            "Będzie mogło czytać skopiowany tu tekst i wstawiać własny, do końca tej sesji.",
            "Bu oturum bitene kadar burada kopyaladığınız metni okuyabilir ve yerine kendi metnini koyabilir.",
            "このセッションが終わるまで、ここでコピーした文字を読み取り、別の文字に置き換えられます。",
            "在本次会话结束前，它可以读取你在这里复制的文字，并换成它自己的文字。",
        ],
    )
}

/// The files of a session.
pub fn files() -> &'static str {
    each("Files", "Fichiers", ["Archivos", "Dateien", "File", "Arquivos", "Bestanden", "Pliki", "Dosyalar", "ファイル", "文件"])
}

/// {name}: the connected device.
pub fn files_sub() -> &'static str {
    each(
        "Send files to {name}. What it sends you arrives in Downloads.",
        "Envoyez des fichiers à {name}. Ce qu'il vous envoie arrive dans Téléchargements.",
        [
            "Envía archivos a {name}. Lo que te envíe llega a Descargas.",
            "Dateien an {name} senden. Was es Ihnen sendet, kommt in „Downloads“ an.",
            "Invia file a {name}. Quello che ti manda arriva in Download.",
            "Envie arquivos para {name}. O que ele enviar chega em Downloads.",
            "Stuur bestanden naar {name}. Wat het jou stuurt, komt in Downloads.",
            "Wysyłaj pliki do {name}. To, co wyśle ci to urządzenie, trafi do Pobranych.",
            "{name} cihazına dosya gönderin. Onun gönderdikleri İndirilenler klasörüne gelir.",
            "{name} にファイルを送れます。届いたファイルは「ダウンロード」に入ります。",
            "向 {name} 发送文件。它发来的文件会保存到“下载”。",
        ],
    )
}

pub fn files_send() -> &'static str {
    each(
        "Send files",
        "Envoyer des fichiers",
        [
            "Enviar archivos",
            "Dateien senden",
            "Invia file",
            "Enviar arquivos",
            "Bestanden sturen",
            "Wyślij pliki",
            "Dosya gönder",
            "ファイルを送る",
            "发送文件",
        ],
    )
}

pub fn files_in() -> &'static str {
    each(
        "Receiving from {name}",
        "Réception depuis {name}",
        [
            "Recibiendo de {name}",
            "Empfang von {name}",
            "Ricezione da {name}",
            "Recebendo de {name}",
            "Ontvangen van {name}",
            "Odbieranie z {name}",
            "{name} cihazından alınıyor",
            "{name} から受信中",
            "正在从 {name} 接收",
        ],
    )
}

pub fn files_out() -> &'static str {
    each(
        "Sending to {name}",
        "Envoi vers {name}",
        [
            "Enviando a {name}",
            "Senden an {name}",
            "Invio a {name}",
            "Enviando para {name}",
            "Sturen naar {name}",
            "Wysyłanie do {name}",
            "{name} cihazına gönderiliyor",
            "{name} に送信中",
            "正在发送到 {name}",
        ],
    )
}

/// The device has not said yes yet.
pub fn files_wait() -> &'static str {
    each(
        "Waiting for {name} to accept",
        "En attente de l'accord de {name}",
        [
            "Esperando a que {name} acepte",
            "Warten auf die Annahme durch {name}",
            "In attesa che {name} accetti",
            "Aguardando {name} aceitar",
            "Wachten tot {name} accepteert",
            "Czekanie na zgodę: {name}",
            "{name} cihazının kabul etmesi bekleniyor",
            "{name} の承認を待っています",
            "正在等待 {name} 接受",
        ],
    )
}

/// The question to the person at the PC.
pub fn files_ask() -> &'static str {
    each(
        "{name} wants to send files to this PC",
        "{name} veut envoyer des fichiers à ce PC",
        [
            "{name} quiere enviar archivos a este PC",
            "{name} möchte Dateien an diesen PC senden",
            "{name} vuole inviare file a questo PC",
            "{name} quer enviar arquivos para este PC",
            "{name} wil bestanden naar deze pc sturen",
            "{name} chce wysłać pliki na ten komputer",
            "{name} bu bilgisayara dosya göndermek istiyor",
            "{name} がこのPCにファイルを送ろうとしています",
            "{name} 想向这台电脑发送文件",
        ],
    )
}

pub fn files_ask_sub() -> &'static str {
    each(
        "They are saved in Downloads. Nothing is replaced and nothing is opened.",
        "Ils sont enregistrés dans Téléchargements. Rien n'est remplacé ni ouvert.",
        [
            "Se guardan en Descargas. No se reemplaza ni se abre nada.",
            "Sie werden in „Downloads“ gespeichert. Nichts wird ersetzt oder geöffnet.",
            "Vengono salvati in Download. Niente viene sostituito né aperto.",
            "Eles são salvos em Downloads. Nada é substituído nem aberto.",
            "Ze worden in Downloads bewaard. Er wordt niets vervangen of geopend.",
            "Zostaną zapisane w Pobranych. Nic nie zostanie zastąpione ani otwarte.",
            "İndirilenler klasörüne kaydedilir. Hiçbir şey değiştirilmez veya açılmaz.",
            "「ダウンロード」に保存します。上書きしたり開いたりはしません。",
            "它们会保存到“下载”。不会替换也不会打开任何文件。",
        ],
    )
}

pub fn files_always() -> &'static str {
    each(
        "Allow every file until this session ends",
        "Tout accepter jusqu'à la fin de la session",
        [
            "Permitir todos los archivos hasta que termine la sesión",
            "Alle Dateien bis zum Ende der Sitzung zulassen",
            "Consenti tutti i file fino alla fine della sessione",
            "Permitir todos os arquivos até o fim da sessão",
            "Alle bestanden toestaan tot de sessie eindigt",
            "Zezwalaj na wszystkie pliki do końca sesji",
            "Oturum bitene kadar tüm dosyalara izin ver",
            "このセッションの間はすべて許可",
            "在本次会话结束前允许所有文件",
        ],
    )
}

pub fn files_saved() -> &'static str {
    each(
        "In Downloads: {files}",
        "Dans Téléchargements : {files}",
        [
            "En Descargas: {files}",
            "In „Downloads“: {files}",
            "In Download: {files}",
            "Em Downloads: {files}",
            "In Downloads: {files}",
            "W Pobranych: {files}",
            "İndirilenler klasöründe: {files}",
            "「ダウンロード」に保存しました: {files}",
            "已保存到“下载”：{files}",
        ],
    )
}

pub fn files_sent() -> &'static str {
    each(
        "Sent: {files}",
        "Envoyé : {files}",
        [
            "Enviado: {files}",
            "Gesendet: {files}",
            "Inviato: {files}",
            "Enviado: {files}",
            "Verstuurd: {files}",
            "Wysłano: {files}",
            "Gönderildi: {files}",
            "送信しました: {files}",
            "已发送：{files}",
        ],
    )
}

pub fn files_refused() -> &'static str {
    each(
        "{name} did not take the files.",
        "{name} n'a pas pris les fichiers.",
        [
            "{name} no aceptó los archivos.",
            "{name} hat die Dateien nicht angenommen.",
            "{name} non ha accettato i file.",
            "{name} não aceitou os arquivos.",
            "{name} heeft de bestanden niet aangenomen.",
            "{name}: pliki nie zostały przyjęte.",
            "{name} dosyaları almadı.",
            "{name} はファイルを受け取りませんでした。",
            "{name} 没有接收这些文件。",
        ],
    )
}

pub fn files_stopped() -> &'static str {
    each(
        "The transfer was stopped.",
        "Le transfert a été arrêté.",
        [
            "La transferencia se detuvo.",
            "Die Übertragung wurde beendet.",
            "Il trasferimento è stato interrotto.",
            "A transferência foi interrompida.",
            "De overdracht is gestopt.",
            "Przesyłanie zostało przerwane.",
            "Aktarım durduruldu.",
            "転送は中止されました。",
            "传输已停止。",
        ],
    )
}

pub fn files_disk() -> &'static str {
    each(
        "The files could not be read or saved. Check the free space on the disk.",
        "Les fichiers n'ont pas pu être lus ou enregistrés. Vérifiez la place libre sur le disque.",
        [
            "No se pudieron leer o guardar los archivos. Comprueba el espacio libre del disco.",
            "Die Dateien konnten nicht gelesen oder gespeichert werden. Prüfen Sie den freien Speicherplatz.",
            "Non è stato possibile leggere o salvare i file. Controlla lo spazio libero sul disco.",
            "Não foi possível ler ou salvar os arquivos. Verifique o espaço livre no disco.",
            "De bestanden konden niet worden gelezen of bewaard. Controleer de vrije ruimte op de schijf.",
            "Nie udało się odczytać lub zapisać plików. Sprawdź wolne miejsce na dysku.",
            "Dosyalar okunamadı veya kaydedilemedi. Diskteki boş alanı kontrol edin.",
            "ファイルを読み取りまたは保存できませんでした。ディスクの空き容量を確認してください。",
            "无法读取或保存文件。请检查磁盘的可用空间。",
        ],
    )
}

/// `files::MAX_FILES`, `files::MAX_OUT`.
pub fn files_limit() -> &'static str {
    each(
        "At most 50 files and 500 MB at once.",
        "50 fichiers et 500 Mo au plus à la fois.",
        [
            "Como máximo 50 archivos y 500 MB a la vez.",
            "Höchstens 50 Dateien und 500 MB auf einmal.",
            "Al massimo 50 file e 500 MB alla volta.",
            "No máximo 50 arquivos e 500 MB por vez.",
            "Hoogstens 50 bestanden en 500 MB tegelijk.",
            "Najwyżej 50 plików i 500 MB naraz.",
            "Tek seferde en fazla 50 dosya ve 500 MB.",
            "一度に送れるのは50ファイル、500 MBまでです。",
            "一次最多 50 个文件、500 MB。",
        ],
    )
}

pub fn files_show() -> &'static str {
    each(
        "Show in folder",
        "Afficher dans le dossier",
        [
            "Mostrar en la carpeta",
            "Im Ordner anzeigen",
            "Mostra nella cartella",
            "Mostrar na pasta",
            "In map tonen",
            "Pokaż w folderze",
            "Klasörde göster",
            "フォルダーで表示",
            "在文件夹中显示",
        ],
    )
}

/// The link was cut ({name}: the device, {time}: how long it may still come back by itself).
pub fn away() -> &'static str {
    each(
        "{name} lost the connection. It can come back by itself for {time}.",
        "{name} a perdu la connexion. Il peut revenir de lui-même pendant {time}.",
        [
            "{name} perdió la conexión. Puede volver por sí solo durante {time}.",
            "{name} hat die Verbindung verloren. Es kann noch {time} lang von selbst zurückkommen.",
            "{name} ha perso la connessione. Può tornare da solo per {time}.",
            "{name} perdeu a conexão. Pode voltar sozinho por {time}.",
            "{name} is de verbinding kwijt. Het kan nog {time} vanzelf terugkomen.",
            "{name}: utracono połączenie. Może wrócić samo jeszcze przez {time}.",
            "{name} bağlantıyı kaybetti. {time} içinde kendiliğinden geri dönebilir.",
            "{name} の接続が切れました。あと {time} は自動で再接続できます。",
            "{name} 的连接已断开。它还可以在 {time} 内自动恢复。",
        ],
    )
}

pub fn not_saved() -> &'static str {
    each(
        "The settings could not be written to the disk. Plume Viewer will try again.",
        "Les réglages n'ont pas pu être écrits sur le disque. Plume Viewer réessaiera.",
        [
            "No se pudieron escribir los ajustes en el disco. Plume Viewer volverá a intentarlo.",
            "Die Einstellungen konnten nicht gespeichert werden. Plume Viewer versucht es erneut.",
            "Non è stato possibile scrivere le impostazioni sul disco. Plume Viewer riproverà.",
            "Não foi possível gravar os ajustes no disco. O Plume Viewer tentará de novo.",
            "De instellingen konden niet op de schijf worden gezet. Plume Viewer probeert het opnieuw.",
            "Nie udało się zapisać ustawień na dysku. Plume Viewer spróbuje ponownie.",
            "Ayarlar diske yazılamadı. Plume Viewer yeniden deneyecek.",
            "設定をディスクに書き込めませんでした。Plume Viewer がもう一度試します。",
            "无法将设置写入磁盘。Plume Viewer 会再试一次。",
        ],
    )
}

/// Replaces {name}, {id}, {site}.
pub fn fill(s: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = s.to_string();
    for (k, v) in pairs {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}
