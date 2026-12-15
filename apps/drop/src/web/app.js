// Plume Drop, the phone page: sends files and text to the PC, and saves what the PC offers.
// The code from the QR code comes after # in the address (browsers never send that part); it is kept on this
// device and sent with every request. Once the person at the PC lets this device in, the PC gives it a key, once:
// it is kept here too and sent with every request. Code, id and key go in headers, never in an address (a Save
// link carries a ticket good for one download instead). This page talks only to the PC that served it.
'use strict';

// The eleven languages of Plume (the same forms of address as the apps: es tú, de Sie, it tu, pt você, nl je, pl ty,
// tr polite). Plume's Chinese is the simplified script.
const TEXTS = {
  en: {
    noCodeTitle: 'Scan the QR code',
    noCodeText: "Open Plume Drop on your PC and scan the code it shows with this device's camera.",
    pendingTitle: 'Waiting for the PC',
    pendingText: 'Accept "{name}" on the PC to start. It is asked only the first time.',
    refusedTitle: 'Not allowed',
    refusedText: 'The PC did not let this device in.',
    revokedTitle: 'Disconnected',
    revokedText: 'The PC disconnected this device.',
    askAgain: 'Ask again',
    badcodeTitle: 'This code has changed',
    badcodeText: 'Scan the new QR code shown in Plume Drop on your PC.',
    busyTitle: 'The PC is busy',
    busyText: 'Trying again in a moment…',
    offline: "Can't reach the PC. Is it on the same Wi-Fi, with Plume Drop open?",
    online: 'Connected',
    sendLabel: 'Send photos and files',
    sendSub: 'Pick one or several. They are saved on the PC.',
    sendSubDesk: 'Pick files, or drop them anywhere on this page.',
    textTitle: 'Text or link',
    textPlaceholder: 'Type or paste here…',
    textNote: 'It shows up in Plume Drop on the PC, ready to copy or open.',
    send: 'Send',
    sent: 'Sent',
    textSent: 'Sent to the PC',
    fromTitle: 'From the PC',
    none: 'Nothing yet. Files, text and links sent from the PC show up here.',
    save: 'Save',
    open: 'Open',
    copy: 'Copy',
    copied: 'Copied',
    waiting: 'Waiting…',
    failed: 'Failed',
    space: 'Not enough free space on the PC',
    retry: 'Retry',
    saved: 'Saved on the PC as {name}',
    drop: 'Drop to send to the PC',
    foot: 'Same Wi-Fi only. Files go straight to the PC, never through the internet.',
    androidPhone: 'Android phone',
    browser: 'Browser',
  },
  fr: {
    noCodeTitle: 'Scannez le QR code',
    noCodeText: "Ouvrez Plume Drop sur votre PC et scannez le code qu'il affiche avec l'appareil photo.",
    pendingTitle: 'En attente du PC',
    pendingText: 'Acceptez « {name} » sur le PC pour commencer. Ce n’est demandé que la première fois.',
    refusedTitle: 'Non autorisé',
    refusedText: 'Le PC a refusé cet appareil.',
    revokedTitle: 'Déconnecté',
    revokedText: 'Le PC a déconnecté cet appareil.',
    askAgain: 'Redemander',
    badcodeTitle: 'Ce code a changé',
    badcodeText: 'Scannez le nouveau QR code affiché dans Plume Drop sur votre PC.',
    busyTitle: 'Le PC est occupé',
    busyText: 'Nouvel essai dans un instant…',
    offline: 'PC injoignable. Est-il sur le même Wi-Fi, avec Plume Drop ouvert ?',
    online: 'Connecté',
    sendLabel: 'Envoyer photos et fichiers',
    sendSub: 'Un ou plusieurs. Ils sont enregistrés sur le PC.',
    sendSubDesk: 'Choisissez des fichiers, ou déposez-les sur cette page.',
    textTitle: 'Texte ou lien',
    textPlaceholder: 'Tapez ou collez ici…',
    textNote: 'Il apparaît dans Plume Drop sur le PC, prêt à être copié ou ouvert.',
    send: 'Envoyer',
    sent: 'Envoyé',
    textSent: 'Envoyé au PC',
    fromTitle: 'Depuis le PC',
    none: 'Rien pour l’instant. Les fichiers, textes et liens envoyés depuis le PC apparaissent ici.',
    save: 'Enregistrer',
    open: 'Ouvrir',
    copy: 'Copier',
    copied: 'Copié',
    waiting: 'En attente…',
    failed: 'Échec',
    space: 'Pas assez d’espace libre sur le PC',
    retry: 'Réessayer',
    saved: 'Enregistré sur le PC : {name}',
    drop: 'Déposez pour envoyer au PC',
    foot: 'Même Wi-Fi uniquement. Les fichiers vont directement au PC, jamais par internet.',
    androidPhone: 'Téléphone Android',
    browser: 'Navigateur',
  },
  es: {
    noCodeTitle: 'Escanea el código QR',
    noCodeText: 'Abre Plume Drop en tu PC y escanea el código que muestra con la cámara de este dispositivo.',
    pendingTitle: 'Esperando al PC',
    pendingText: 'Acepta «{name}» en el PC para empezar. Solo se pregunta la primera vez.',
    refusedTitle: 'No permitido',
    refusedText: 'El PC no ha dejado entrar a este dispositivo.',
    revokedTitle: 'Desconectado',
    revokedText: 'El PC ha desconectado este dispositivo.',
    askAgain: 'Volver a pedir',
    badcodeTitle: 'Este código ha cambiado',
    badcodeText: 'Escanea el nuevo código QR que muestra Plume Drop en tu PC.',
    busyTitle: 'El PC está ocupado',
    busyText: 'Se volverá a intentar en un momento…',
    offline: 'No se puede conectar con el PC. ¿Está en la misma wifi, con Plume Drop abierto?',
    online: 'Conectado',
    sendLabel: 'Enviar fotos y archivos',
    sendSub: 'Elige uno o varios. Se guardan en el PC.',
    sendSubDesk: 'Elige archivos o suéltalos en cualquier parte de esta página.',
    textTitle: 'Texto o enlace',
    textPlaceholder: 'Escribe o pega aquí…',
    textNote: 'Aparece en Plume Drop en el PC, listo para copiar o abrir.',
    send: 'Enviar',
    sent: 'Enviado',
    textSent: 'Enviado al PC',
    fromTitle: 'Desde el PC',
    none: 'Nada por ahora. Aquí aparecen los archivos, textos y enlaces enviados desde el PC.',
    save: 'Guardar',
    open: 'Abrir',
    copy: 'Copiar',
    copied: 'Copiado',
    waiting: 'Esperando…',
    failed: 'Error',
    space: 'No hay suficiente espacio libre en el PC',
    retry: 'Reintentar',
    saved: 'Guardado en el PC como {name}',
    drop: 'Suelta para enviar al PC',
    foot: 'Solo en la misma wifi. Los archivos van directamente al PC, nunca por internet.',
    androidPhone: 'Teléfono Android',
    browser: 'Navegador',
  },
  de: {
    noCodeTitle: 'QR-Code scannen',
    noCodeText: 'Öffnen Sie Plume Drop auf Ihrem PC und scannen Sie den angezeigten Code mit der Kamera dieses Geräts.',
    pendingTitle: 'Warten auf den PC',
    pendingText: 'Erlauben Sie „{name}“ auf dem PC, um zu beginnen. Das wird nur beim ersten Mal gefragt.',
    refusedTitle: 'Nicht erlaubt',
    refusedText: 'Der PC hat dieses Gerät nicht zugelassen.',
    revokedTitle: 'Getrennt',
    revokedText: 'Der PC hat dieses Gerät getrennt.',
    askAgain: 'Erneut fragen',
    badcodeTitle: 'Dieser Code hat sich geändert',
    badcodeText: 'Scannen Sie den neuen QR-Code, den Plume Drop auf Ihrem PC zeigt.',
    busyTitle: 'Der PC ist beschäftigt',
    busyText: 'Neuer Versuch in einem Moment…',
    offline: 'PC nicht erreichbar. Ist er im selben WLAN, mit geöffnetem Plume Drop?',
    online: 'Verbunden',
    sendLabel: 'Fotos und Dateien senden',
    sendSub: 'Wählen Sie eine oder mehrere aus. Sie werden auf dem PC gespeichert.',
    sendSubDesk: 'Wählen Sie Dateien aus oder ziehen Sie sie irgendwo auf diese Seite.',
    textTitle: 'Text oder Link',
    textPlaceholder: 'Hier tippen oder einfügen…',
    textNote: 'Erscheint in Plume Drop auf dem PC, bereit zum Kopieren oder Öffnen.',
    send: 'Senden',
    sent: 'Gesendet',
    textSent: 'An den PC gesendet',
    fromTitle: 'Vom PC',
    none: 'Noch nichts. Dateien, Texte und Links, die vom PC gesendet werden, erscheinen hier.',
    save: 'Speichern',
    open: 'Öffnen',
    copy: 'Kopieren',
    copied: 'Kopiert',
    waiting: 'Warten…',
    failed: 'Fehlgeschlagen',
    space: 'Nicht genug freier Speicher auf dem PC',
    retry: 'Wiederholen',
    saved: 'Auf dem PC gespeichert als {name}',
    drop: 'Ablegen, um an den PC zu senden',
    foot: 'Nur im selben WLAN. Dateien gehen direkt an den PC, nie über das Internet.',
    androidPhone: 'Android-Handy',
    browser: 'Browser',
  },
  it: {
    noCodeTitle: 'Inquadra il codice QR',
    noCodeText: 'Apri Plume Drop sul PC e inquadra il codice che mostra con la fotocamera di questo dispositivo.',
    pendingTitle: 'In attesa del PC',
    pendingText: 'Accetta «{name}» sul PC per iniziare. Viene chiesto solo la prima volta.',
    refusedTitle: 'Non consentito',
    refusedText: 'Il PC non ha fatto entrare questo dispositivo.',
    revokedTitle: 'Disconnesso',
    revokedText: 'Il PC ha disconnesso questo dispositivo.',
    askAgain: 'Chiedi di nuovo',
    badcodeTitle: 'Questo codice è cambiato',
    badcodeText: 'Inquadra il nuovo codice QR mostrato da Plume Drop sul PC.',
    busyTitle: 'Il PC è occupato',
    busyText: 'Nuovo tentativo tra un momento…',
    offline: 'Impossibile raggiungere il PC. È sulla stessa rete Wi-Fi, con Plume Drop aperto?',
    online: 'Connesso',
    sendLabel: 'Invia foto e file',
    sendSub: 'Scegline uno o più. Vengono salvati sul PC.',
    sendSubDesk: 'Scegli i file o trascinali in un punto qualsiasi della pagina.',
    textTitle: 'Testo o link',
    textPlaceholder: 'Scrivi o incolla qui…',
    textNote: 'Compare in Plume Drop sul PC, pronto da copiare o aprire.',
    send: 'Invia',
    sent: 'Inviato',
    textSent: 'Inviato al PC',
    fromTitle: 'Dal PC',
    none: 'Ancora niente. Qui compaiono i file, i testi e i link inviati dal PC.',
    save: 'Salva',
    open: 'Apri',
    copy: 'Copia',
    copied: 'Copiato',
    waiting: 'In attesa…',
    failed: 'Non riuscito',
    space: 'Spazio libero insufficiente sul PC',
    retry: 'Riprova',
    saved: 'Salvato sul PC come {name}',
    drop: 'Rilascia per inviare al PC',
    foot: 'Solo sulla stessa rete Wi-Fi. I file vanno direttamente al PC, mai attraverso internet.',
    androidPhone: 'Telefono Android',
    browser: 'Browser',
  },
  pt: {
    noCodeTitle: 'Escaneie o código QR',
    noCodeText: 'Abra o Plume Drop no seu PC e escaneie o código que ele mostra com a câmera deste aparelho.',
    pendingTitle: 'Aguardando o PC',
    pendingText: 'Aceite "{name}" no PC para começar. Isso só é pedido na primeira vez.',
    refusedTitle: 'Não permitido',
    refusedText: 'O PC não deixou este aparelho entrar.',
    revokedTitle: 'Desconectado',
    revokedText: 'O PC desconectou este aparelho.',
    askAgain: 'Pedir de novo',
    badcodeTitle: 'Este código mudou',
    badcodeText: 'Escaneie o novo código QR mostrado no Plume Drop do seu PC.',
    busyTitle: 'O PC está ocupado',
    busyText: 'Tentando de novo em instantes…',
    offline: 'Não foi possível acessar o PC. Ele está no mesmo Wi-Fi, com o Plume Drop aberto?',
    online: 'Conectado',
    sendLabel: 'Enviar fotos e arquivos',
    sendSub: 'Escolha um ou vários. Eles são salvos no PC.',
    sendSubDesk: 'Escolha arquivos ou solte-os em qualquer lugar desta página.',
    textTitle: 'Texto ou link',
    textPlaceholder: 'Digite ou cole aqui…',
    textNote: 'Aparece no Plume Drop do PC, pronto para copiar ou abrir.',
    send: 'Enviar',
    sent: 'Enviado',
    textSent: 'Enviado ao PC',
    fromTitle: 'Do PC',
    none: 'Nada ainda. Arquivos, textos e links enviados do PC aparecem aqui.',
    save: 'Salvar',
    open: 'Abrir',
    copy: 'Copiar',
    copied: 'Copiado',
    waiting: 'Aguardando…',
    failed: 'Falhou',
    space: 'Não há espaço livre suficiente no PC',
    retry: 'Tentar de novo',
    saved: 'Salvo no PC como {name}',
    drop: 'Solte para enviar ao PC',
    foot: 'Somente no mesmo Wi-Fi. Os arquivos vão direto para o PC, nunca pela internet.',
    androidPhone: 'Celular Android',
    browser: 'Navegador',
  },
  nl: {
    noCodeTitle: 'Scan de QR-code',
    noCodeText: 'Open Plume Drop op je pc en scan de code die het toont met de camera van dit apparaat.',
    pendingTitle: 'Wachten op de pc',
    pendingText: 'Accepteer "{name}" op de pc om te beginnen. Dit wordt alleen de eerste keer gevraagd.',
    refusedTitle: 'Niet toegestaan',
    refusedText: 'De pc heeft dit apparaat niet toegelaten.',
    revokedTitle: 'Verbinding verbroken',
    revokedText: 'De pc heeft de verbinding met dit apparaat verbroken.',
    askAgain: 'Opnieuw vragen',
    badcodeTitle: 'Deze code is gewijzigd',
    badcodeText: 'Scan de nieuwe QR-code die Plume Drop op je pc toont.',
    busyTitle: 'De pc is bezet',
    busyText: 'Zo meteen een nieuwe poging…',
    offline: 'De pc is niet bereikbaar. Zit hij op dezelfde wifi, met Plume Drop open?',
    online: 'Verbonden',
    sendLabel: "Foto's en bestanden sturen",
    sendSub: 'Kies er een of meer. Ze worden op de pc opgeslagen.',
    sendSubDesk: 'Kies bestanden, of zet ze ergens op deze pagina neer.',
    textTitle: 'Tekst of link',
    textPlaceholder: 'Typ of plak hier…',
    textNote: 'Verschijnt in Plume Drop op de pc, klaar om te kopiëren of te openen.',
    send: 'Sturen',
    sent: 'Verstuurd',
    textSent: 'Naar de pc gestuurd',
    fromTitle: 'Van de pc',
    none: 'Nog niets. Bestanden, teksten en links die vanaf de pc worden gestuurd, verschijnen hier.',
    save: 'Opslaan',
    open: 'Openen',
    copy: 'Kopiëren',
    copied: 'Gekopieerd',
    waiting: 'Wachten…',
    failed: 'Mislukt',
    space: 'Niet genoeg vrije ruimte op de pc',
    retry: 'Opnieuw',
    saved: 'Op de pc opgeslagen als {name}',
    drop: 'Loslaten om naar de pc te sturen',
    foot: 'Alleen op dezelfde wifi. Bestanden gaan direct naar de pc, nooit via internet.',
    androidPhone: 'Android-telefoon',
    browser: 'Browser',
  },
  pl: {
    noCodeTitle: 'Zeskanuj kod QR',
    noCodeText: 'Otwórz Plume Drop na komputerze i zeskanuj wyświetlony kod aparatem tego urządzenia.',
    pendingTitle: 'Czekanie na komputer',
    pendingText: 'Zaakceptuj „{name}” na komputerze, aby zacząć. Pytanie pojawia się tylko za pierwszym razem.',
    refusedTitle: 'Brak zgody',
    refusedText: 'Komputer nie wpuścił tego urządzenia.',
    revokedTitle: 'Rozłączono',
    revokedText: 'Komputer rozłączył to urządzenie.',
    askAgain: 'Poproś ponownie',
    badcodeTitle: 'Ten kod się zmienił',
    badcodeText: 'Zeskanuj nowy kod QR wyświetlany przez Plume Drop na komputerze.',
    busyTitle: 'Komputer jest zajęty',
    busyText: 'Ponowna próba za chwilę…',
    offline: 'Brak połączenia z komputerem. Czy jest w tej samej sieci Wi-Fi, z otwartym Plume Drop?',
    online: 'Połączono',
    sendLabel: 'Wyślij zdjęcia i pliki',
    sendSub: 'Wybierz jeden lub kilka. Zostaną zapisane na komputerze.',
    sendSubDesk: 'Wybierz pliki albo upuść je w dowolnym miejscu tej strony.',
    textTitle: 'Tekst lub link',
    textPlaceholder: 'Wpisz lub wklej tutaj…',
    textNote: 'Pojawi się w Plume Drop na komputerze, gotowy do skopiowania lub otwarcia.',
    send: 'Wyślij',
    sent: 'Wysłano',
    textSent: 'Wysłano na komputer',
    fromTitle: 'Z komputera',
    none: 'Na razie nic. Tutaj pojawią się pliki, teksty i linki wysłane z komputera.',
    save: 'Zapisz',
    open: 'Otwórz',
    copy: 'Kopiuj',
    copied: 'Skopiowano',
    waiting: 'Czekanie…',
    failed: 'Błąd',
    space: 'Za mało wolnego miejsca na komputerze',
    retry: 'Ponów',
    saved: 'Zapisano na komputerze jako {name}',
    drop: 'Upuść, aby wysłać na komputer',
    foot: 'Tylko w tej samej sieci Wi-Fi. Pliki trafiają prosto na komputer, nigdy przez internet.',
    androidPhone: 'Telefon z Androidem',
    browser: 'Przeglądarka',
  },
  tr: {
    noCodeTitle: 'QR kodunu tarayın',
    noCodeText: "Bilgisayarınızda Plume Drop'u açın ve gösterdiği kodu bu cihazın kamerasıyla tarayın.",
    pendingTitle: 'Bilgisayar bekleniyor',
    pendingText: 'Başlamak için bilgisayarda "{name}" cihazına izin verin. Bu yalnızca ilk seferde sorulur.',
    refusedTitle: 'İzin verilmedi',
    refusedText: 'Bilgisayar bu cihaza izin vermedi.',
    revokedTitle: 'Bağlantı kesildi',
    revokedText: 'Bilgisayar bu cihazın bağlantısını kesti.',
    askAgain: 'Yeniden iste',
    badcodeTitle: 'Bu kod değişti',
    badcodeText: "Bilgisayarınızdaki Plume Drop'un gösterdiği yeni QR kodunu tarayın.",
    busyTitle: 'Bilgisayar meşgul',
    busyText: 'Birazdan yeniden denenecek…',
    offline: 'Bilgisayara ulaşılamıyor. Aynı Wi-Fi ağında mı ve Plume Drop açık mı?',
    online: 'Bağlı',
    sendLabel: 'Fotoğraf ve dosya gönder',
    sendSub: 'Bir veya birkaç tane seçin. Bilgisayara kaydedilirler.',
    sendSubDesk: 'Dosyaları seçin veya bu sayfada herhangi bir yere bırakın.',
    textTitle: 'Metin veya bağlantı',
    textPlaceholder: 'Buraya yazın veya yapıştırın…',
    textNote: "Bilgisayardaki Plume Drop'ta görünür, kopyalanmaya veya açılmaya hazır.",
    send: 'Gönder',
    sent: 'Gönderildi',
    textSent: 'Bilgisayara gönderildi',
    fromTitle: 'Bilgisayardan',
    none: 'Henüz bir şey yok. Bilgisayardan gönderilen dosyalar, metinler ve bağlantılar burada görünür.',
    save: 'Kaydet',
    open: 'Aç',
    copy: 'Kopyala',
    copied: 'Kopyalandı',
    waiting: 'Bekleniyor…',
    failed: 'Başarısız',
    space: 'Bilgisayarda yeterli boş alan yok',
    retry: 'Yeniden dene',
    saved: 'Bilgisayara {name} olarak kaydedildi',
    drop: 'Bilgisayara göndermek için bırakın',
    foot: 'Yalnızca aynı Wi-Fi ağında. Dosyalar doğrudan bilgisayara gider, asla internetten geçmez.',
    androidPhone: 'Android telefon',
    browser: 'Tarayıcı',
  },
  ja: {
    noCodeTitle: 'QR コードをスキャン',
    noCodeText: 'PC で Plume Drop を開き、表示されたコードをこのデバイスのカメラでスキャンしてください。',
    pendingTitle: 'PC を待っています',
    pendingText: 'PC で「{name}」を許可すると始まります。確認は初回のみです。',
    refusedTitle: '許可されませんでした',
    refusedText: 'PC はこのデバイスの接続を許可しませんでした。',
    revokedTitle: '切断されました',
    revokedText: 'PC がこのデバイスを切断しました。',
    askAgain: 'もう一度リクエスト',
    badcodeTitle: 'コードが変わりました',
    badcodeText: 'PC の Plume Drop に表示されている新しい QR コードをスキャンしてください。',
    busyTitle: 'PC が混み合っています',
    busyText: 'まもなく再試行します…',
    offline: 'PC に接続できません。同じ Wi-Fi につながっていて、Plume Drop が開いていますか？',
    online: '接続済み',
    sendLabel: '写真とファイルを送信',
    sendSub: '1 つ以上選んでください。PC に保存されます。',
    sendSubDesk: 'ファイルを選ぶか、このページのどこかにドロップしてください。',
    textTitle: 'テキストまたはリンク',
    textPlaceholder: 'ここに入力または貼り付け…',
    textNote: 'PC の Plume Drop に表示され、コピーしたり開いたりできます。',
    send: '送信',
    sent: '送信済み',
    textSent: 'PC に送信しました',
    fromTitle: 'PC から',
    none: 'まだ何もありません。PC から送られたファイル、テキスト、リンクがここに表示されます。',
    save: '保存',
    open: '開く',
    copy: 'コピー',
    copied: 'コピーしました',
    waiting: '待機中…',
    failed: '失敗',
    space: 'PC の空き容量が足りません',
    retry: '再試行',
    saved: 'PC に {name} として保存しました',
    drop: 'ドロップして PC に送信',
    foot: '同じ Wi-Fi 内でのみ使えます。ファイルはインターネットを経由せず、PC に直接届きます。',
    androidPhone: 'Android スマートフォン',
    browser: 'ブラウザー',
  },
  zh: {
    noCodeTitle: '扫描二维码',
    noCodeText: '在电脑上打开 Plume Drop，用这台设备的相机扫描它显示的二维码。',
    pendingTitle: '正在等待电脑',
    pendingText: '在电脑上允许“{name}”即可开始。只有第一次需要确认。',
    refusedTitle: '未获允许',
    refusedText: '电脑没有允许这台设备连接。',
    revokedTitle: '已断开',
    revokedText: '电脑已断开这台设备。',
    askAgain: '重新请求',
    badcodeTitle: '二维码已更换',
    badcodeText: '请扫描电脑上 Plume Drop 显示的新二维码。',
    busyTitle: '电脑正忙',
    busyText: '稍后将自动重试…',
    offline: '无法连接电脑。它是否在同一 Wi-Fi 下，并且 Plume Drop 已打开？',
    online: '已连接',
    sendLabel: '发送照片和文件',
    sendSub: '可选择一个或多个，它们会保存到电脑上。',
    sendSubDesk: '选择文件，或将它们拖放到此页面的任意位置。',
    textTitle: '文本或链接',
    textPlaceholder: '在此输入或粘贴…',
    textNote: '它会显示在电脑上的 Plume Drop 中，可直接复制或打开。',
    send: '发送',
    sent: '已发送',
    textSent: '已发送到电脑',
    fromTitle: '来自电脑',
    none: '暂无内容。从电脑发送的文件、文本和链接会显示在这里。',
    save: '保存',
    open: '打开',
    copy: '复制',
    copied: '已复制',
    waiting: '等待中…',
    failed: '失败',
    space: '电脑上的可用空间不足',
    retry: '重试',
    saved: '已在电脑上保存为 {name}',
    drop: '拖放到这里，发送到电脑',
    foot: '仅限同一 Wi-Fi。文件直接发送到电脑，绝不经过互联网。',
    androidPhone: 'Android 手机',
    browser: '浏览器',
  },
};

// The first of the phone's languages that Plume speaks, else English. Plume's Chinese is the simplified script, as
// on the PC: Taiwan, Hong Kong, Macao and "Hant" are not given it.
function pickLang(list) {
  for (const raw of list) {
    const tag = String(raw || '').toLowerCase().replace(/_/g, '-');
    const base = tag.split('-')[0];
    if (base === 'zh') {
      if (/-hans(-|$)/.test(tag) || !/-(hant|tw|hk|mo)(-|$)/.test(tag)) return 'zh';
    } else if (Object.prototype.hasOwnProperty.call(TEXTS, base)) {
      return base;
    }
  }
  return 'en';
}

const LANG = pickLang(navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || 'en']);
const L = TEXTS[LANG];
document.documentElement.lang = LANG;

const $ = (id) => document.getElementById(id);
const fill = (s, vars) => s.replace(/\{(\w+)\}/g, (_, k) => (vars[k] ?? ''));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function store(key, value) {
  try {
    if (value === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, value);
  } catch (_) { /* private mode: kept for this visit only */ }
  return value;
}

// ───────── who this device is ─────────

function randomId() {
  const b = new Uint8Array(16);
  crypto.getRandomValues(b);
  return Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
}

function deviceName() {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return 'iPhone';
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 'iPad';
  const m = ua.match(/Android[^;)]*;\s*([^;)]+?)(?:\s+Build\/|\))/);
  if (m && m[1] && m[1].length > 1 && !/^(K|wv|Linux|U)$/i.test(m[1].trim())) return m[1].trim();
  if (/Android/.test(ua)) return L.androidPhone;
  if (/Windows/.test(ua)) return 'Windows PC';
  if (/Macintosh/.test(ua)) return 'Mac';
  if (/CrOS/.test(ua)) return 'Chromebook';
  if (/Linux/.test(ua)) return 'Linux PC';
  return L.browser;
}

let token = '';
let device = '';
let key = '';
let rev = 0;
let status = '';
let polling = false;
const desktop = !/Android|iPhone|iPad|Mobile/.test(navigator.userAgent) && navigator.maxTouchPoints < 2;

function headers(extra) {
  const h = { 'X-Drop-Token': token, 'X-Drop-Device': device };
  if (key) h['X-Drop-Key'] = key;
  return Object.assign(h, extra || {});
}

// the key the PC gives once, in the answer that follows its OK
function keep(j) {
  if (j && j.key) key = store('pd.key', j.key);
}

function forget(k) {
  try { localStorage.removeItem(k); } catch (_) { /* private mode */ }
}

// the PC does not know this id with this key (it was disconnected and restarted, or the key never arrived):
// this device starts again under a new id, and the PC asks the person once more
let restarts = 0;
function startOver() {
  forget('pd.key');
  key = '';
  device = store('pd.dev2', randomId());
  status = '';
  rev = 0;
  polling = false;
  restarts += 1;
  if (restarts > 3) return gate('none');
  gate('pending');
  return hello(false);
}

async function isRekey(r) {
  if (r.status !== 403) return false;
  try { return (await r.clone().json()).status === 'rekey'; } catch (_) { return false; }
}

// ───────── state on screen ─────────

let toastTimer = 0;
function toast(text) {
  const t = $('toast');
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, 3200);
}

function online(on) {
  const d = $('dot');
  d.className = 'dot ' + (on ? 'on' : 'off');
  d.title = on ? L.online : L.offline;
}

function gate(kind) {
  const titles = { none: 'noCode', pending: 'pending', refused: 'refused', revoked: 'revoked', badcode: 'badcode', busy: 'busy' };
  // a word this page does not know (from a newer PC): it waits, as for 'pending'
  const k = titles[kind] || 'pending';
  $('app').hidden = true;
  $('gate').hidden = false;
  $('gateTitle').textContent = L[k + 'Title'];
  $('gateText').textContent = fill(L[k + 'Text'], { name: deviceName() });
  $('spin').hidden = !(k === 'pending' || k === 'busy');
  const retry = $('retry');
  retry.hidden = !(kind === 'refused' || kind === 'revoked');
  retry.textContent = L.askAgain;
}

function setStatus(s) {
  if (s === status) return;
  status = s;
  if (s === 'allowed') {
    $('gate').hidden = true;
    $('app').hidden = false;
  } else {
    gate(s);
  }
}

// ───────── talking to the PC ─────────

async function hello(retry) {
  try {
    const r = await fetch('/api/hello', {
      method: 'POST',
      headers: headers({ 'Content-Type': 'application/json' }),
      body: JSON.stringify({ name: deviceName(), retry: !!retry }),
      cache: 'no-store',
    });
    if (r.status === 401) return setStatus('badcode');
    if (await isRekey(r)) return startOver();
    if (r.status === 429 || r.status === 503) {
      // the PC cannot take this device now (too many devices asking at once, or too many wrong codes from this
      // network address): the page says so and asks again in a while
      online(true);
      setStatus('busy');
      await sleep(5000);
      return hello(retry);
    }
    const j = await r.json();
    keep(j);
    online(true);
    if (j.pc) $('pc').textContent = j.pc;
    setStatus(j.status);
  } catch (_) {
    online(false);
  }
  loop();
}

async function loop() {
  if (polling) return;
  polling = true;
  let failures = 0;
  while (true) {
    try {
      const r = await fetch(`/api/poll?since=${rev}`, { headers: headers(), cache: 'no-store' });
      if (r.status === 401) { setStatus('badcode'); break; }
      if (await isRekey(r)) { polling = false; return startOver(); }
      if (!r.ok) throw new Error(String(r.status));
      const j = await r.json();
      keep(j);
      failures = 0;
      if (j.status === 'unknown') {
        // the PC was restarted and forgot this visit: say hello again (it asks the PC if needed)
        polling = false;
        rev = 0;
        return hello(false);
      }
      online(true);
      rev = j.rev;
      if (j.pc) $('pc').textContent = j.pc;
      setStatus(j.status);
      if (j.status === 'allowed') offers(j.offers || []);
      if (j.status === 'refused' || j.status === 'revoked') break;
    } catch (_) {
      failures += 1;
      online(false);
      if (failures === 2) toast(L.offline);
      await sleep(Math.min(2000 * failures, 10000));
    }
  }
  polling = false;
}

// ───────── sending files ─────────

const queue = [];
let sending = false;

function row(name, sub) {
  const li = document.createElement('li');
  li.className = 'item';
  const icon = document.createElement('div');
  icon.className = 'thumb';
  icon.innerHTML = '<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M5.5 11.5 12 5l6.5 6.5"/></svg>';
  const meta = document.createElement('div');
  meta.className = 'meta';
  const n = document.createElement('div');
  n.className = 'name';
  n.textContent = name;
  const s = document.createElement('div');
  s.className = 'sub';
  s.textContent = sub;
  meta.append(n, s);
  li.append(icon, meta);
  return { li, meta, sub: s };
}

function addFiles(list) {
  for (const file of list) {
    const r = row(file.name, L.waiting);
    const bar = document.createElement('div');
    bar.className = 'bar';
    const fillBar = document.createElement('i');
    bar.append(fillBar);
    r.meta.append(bar);
    $('queue').prepend(r.li);
    queue.push({ file, r, bar, fillBar });
  }
  pump();
}

async function pump() {
  if (sending) return;
  sending = true;
  while (queue.length) await upload(queue.shift());
  sending = false;
}

function upload(it) {
  return new Promise((done) => {
    const x = new XMLHttpRequest();
    x.open('POST', `/api/upload?name=${encodeURIComponent(it.file.name)}`);
    const h = headers();
    for (const k in h) x.setRequestHeader(k, h[k]);
    it.bar.hidden = false;
    it.r.sub.className = 'sub';
    x.upload.onprogress = (e) => {
      if (!e.lengthComputable) return;
      const p = e.total ? e.loaded / e.total : 1;
      it.fillBar.style.width = `${Math.round(p * 100)}%`;
      it.r.sub.textContent = `${size(e.loaded)} / ${size(e.total)}`;
    };
    const fail = () => {
      it.bar.hidden = true;
      it.r.sub.className = 'sub bad';
      it.r.sub.textContent = L.failed + ' · ';
      const again = document.createElement('a');
      again.href = '#';
      again.textContent = L.retry;
      again.onclick = (e) => {
        e.preventDefault();
        again.remove();
        it.r.sub.className = 'sub';
        it.r.sub.textContent = L.waiting;
        queue.push(it);
        pump();
      };
      it.r.sub.append(again);
      done();
    };
    x.onload = () => {
      if (x.status !== 200) {
        if (x.status === 401) setStatus('badcode');
        let why = '';
        try { why = JSON.parse(x.responseText).status || ''; } catch (_) { /* no answer */ }
        if (why === 'rekey') { startOver(); return fail(); }
        fail();
        if (why === 'space') { it.r.sub.firstChild.textContent = L.space + ' · '; toast(L.space); }
        return;
      }
      let saved = it.file.name;
      try { saved = JSON.parse(x.responseText).name || saved; } catch (_) { /* keeps the name */ }
      it.bar.hidden = true;
      it.r.sub.className = 'sub ok';
      it.r.sub.textContent = `${L.sent} · ${size(it.file.size)}`;
      it.r.sub.title = fill(L.saved, { name: saved });
      done();
    };
    x.onerror = fail;
    x.onabort = fail;
    // the file itself is the body: the browser streams it from the disk
    x.send(it.file);
  });
}

function size(n) {
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i += 1; }
  return i === 0 ? `${n} B` : `${n < 10 ? n.toFixed(1) : Math.round(n)} ${u[i]}`;
}

// ───────── sending text ─────────

async function sendText() {
  const area = $('text');
  const text = area.value;
  if (!text.trim()) return;
  const b = $('sendText');
  b.disabled = true;
  try {
    const r = await fetch('/api/text', {
      method: 'POST',
      headers: headers({ 'Content-Type': 'application/json' }),
      body: JSON.stringify({ text }),
      cache: 'no-store',
    });
    if (r.status === 401) setStatus('badcode');
    if (await isRekey(r)) { b.disabled = false; return startOver(); }
    if (!r.ok) throw new Error(String(r.status));
    area.value = '';
    toast(L.textSent);
  } catch (_) {
    toast(L.offline);
  }
  b.disabled = false;
}

// ───────── what the PC offers ─────────

let shown = '';
let saveLinks = {}; // offer id -> its Save button
let previews = []; // picture previews of the list shown (blob addresses, freed when the list changes)

// a picture's preview: fetched with the headers, shown from memory
async function preview(img, id) {
  try {
    const r = await fetch(`/api/file/${id}?inline=1`, { headers: headers(), cache: 'no-store' });
    if (!r.ok) return;
    const url = URL.createObjectURL(await r.blob());
    previews.push(url);
    img.src = url;
  } catch (_) { /* no preview */ }
}

async function copy(text, button) {
  let ok = false;
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      ok = true;
    }
  } catch (_) { /* falls back below */ }
  if (!ok) {
    // a page on the local network is not a "secure context": the old way still works there
    const t = document.createElement('textarea');
    t.value = text;
    t.setAttribute('readonly', '');
    t.className = 'offscreen';
    t.style.position = 'fixed';
    t.style.opacity = '0';
    document.body.append(t);
    t.select();
    t.setSelectionRange(0, text.length);
    try { ok = document.execCommand('copy'); } catch (_) { ok = false; }
    t.remove();
  }
  if (ok && button) {
    const before = button.textContent;
    button.textContent = L.copied;
    setTimeout(() => { button.textContent = before; }, 1600);
  }
}

function button(label, ghost) {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'btn small' + (ghost ? ' ghost' : '');
  b.textContent = label;
  return b;
}

function offers(list) {
  const ids = JSON.stringify(list.map((o) => o.id));
  if (ids === shown) {
    // the same list: a saved file came back with a new ticket
    for (const o of list) if (o.ticket && saveLinks[o.id]) saveLinks[o.id].href = `/api/dl/${o.ticket}`;
    return;
  }
  shown = ids;
  saveLinks = {};
  for (const url of previews) URL.revokeObjectURL(url);
  previews = [];
  const ul = $('offers');
  ul.textContent = '';
  $('none').hidden = list.length > 0;
  for (const o of list) {
    const li = document.createElement('li');
    li.className = 'item';
    let thumb;
    if (o.image) {
      thumb = document.createElement('img');
      thumb.className = 'thumb';
      thumb.alt = '';
      preview(thumb, o.id);
    } else {
      thumb = document.createElement('div');
      thumb.className = 'thumb';
      const paths = {
        file: '<path d="M7 3h7l4 4v14H7z"/><path d="M14 3v4h4"/>',
        link: '<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>',
        text: '<path d="M5 6h14M5 11h14M5 16h9"/>',
      };
      thumb.innerHTML = `<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${paths[o.kind] || paths.file}</svg>`;
    }
    const meta = document.createElement('div');
    meta.className = 'meta';
    const n = document.createElement('div');
    const acts = document.createElement('div');
    acts.className = 'acts';
    if (o.kind === 'file') {
      n.className = 'name';
      n.textContent = o.name;
      const s = document.createElement('div');
      s.className = 'sub';
      s.textContent = o.sizeText;
      meta.append(n, s);
      const a = document.createElement('a');
      a.className = 'btn small';
      a.textContent = L.save;
      // a ticket good for one download: the PC sends a new one for the next save
      a.href = `/api/dl/${o.ticket}`;
      a.setAttribute('download', o.name);
      saveLinks[o.id] = a;
      acts.append(a);
    } else {
      n.className = o.kind === 'link' ? 'name' : 'textbody';
      n.textContent = o.name;
      meta.append(n);
      if (o.kind === 'link') {
        const a = document.createElement('a');
        a.className = 'btn small';
        a.textContent = L.open;
        a.href = o.name;
        a.target = '_blank';
        a.rel = 'noopener noreferrer';
        acts.append(a);
      }
      const c = button(L.copy, o.kind === 'link');
      c.onclick = () => copy(o.name, c);
      acts.append(c);
    }
    li.append(thumb, meta, acts);
    ul.append(li);
  }
}

// ───────── start ─────────

function start() {
  for (const [id, key] of [['sendLabel', 'sendLabel'], ['textTitle', 'textTitle'], ['textNote', 'textNote'], ['sendText', 'send'], ['fromTitle', 'fromTitle'], ['none', 'none'], ['foot', 'foot'], ['dropText', 'drop']]) {
    $(id).textContent = L[key];
  }
  $('sendSub').textContent = desktop ? L.sendSubDesk : L.sendSub;
  $('text').placeholder = L.textPlaceholder;

  const code = location.hash.slice(1);
  if (code) {
    store('pd.token', code);
    // the code leaves the address bar (screenshots, shared tabs)
    history.replaceState(null, '', location.pathname);
  }
  token = store('pd.token') || '';
  // an id from before keys ('pd.device') proved nothing by itself: this device starts under a new one
  forget('pd.device');
  key = store('pd.key') || '';
  device = store('pd.dev2') || store('pd.dev2', randomId());

  $('files').addEventListener('change', (e) => {
    addFiles(Array.from(e.target.files || []));
    e.target.value = '';
  });
  $('sendText').addEventListener('click', sendText);
  $('text').addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) sendText();
  });
  $('retry').addEventListener('click', () => {
    status = '';
    gate('pending');
    hello(true);
  });

  // a computer's browser: files dropped on the page are sent
  let depth = 0;
  const zone = $('drop');
  document.addEventListener('dragenter', (e) => {
    if (status !== 'allowed' || !e.dataTransfer || !Array.from(e.dataTransfer.types).includes('Files')) return;
    depth += 1;
    zone.hidden = false;
  });
  document.addEventListener('dragleave', () => {
    depth = Math.max(0, depth - 1);
    if (!depth) zone.hidden = true;
  });
  document.addEventListener('dragover', (e) => e.preventDefault());
  document.addEventListener('drop', (e) => {
    e.preventDefault();
    depth = 0;
    zone.hidden = true;
    if (status === 'allowed' && e.dataTransfer && e.dataTransfer.files.length) addFiles(Array.from(e.dataTransfer.files));
  });

  // a new code scanned while the page is open (same address, new #code)
  window.addEventListener('hashchange', () => {
    const fresh = location.hash.slice(1);
    if (!fresh) return;
    token = store('pd.token', fresh);
    history.replaceState(null, '', location.pathname);
    status = '';
    rev = 0;
    gate('pending');
    hello(false);
  });

  if (!token) {
    gate('none');
    return;
  }
  gate('pending');
  hello(false);
}

start();
