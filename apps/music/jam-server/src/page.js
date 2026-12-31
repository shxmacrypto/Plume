// The page behind an invite link: no script at all, everything escaped, in the language of the browser (eleven, like
// the apps; English when none of them is asked for).

/// The web player; what follows "#" stays in the browser, so the site never sees the code.
const PLAYER = "https://plumeweb.netlify.app/musique#jam=";
const DOWNLOAD = "https://github.com/shxmacrypto/plume/releases/latest/download/PlumeSetup.exe";

/// The texts of the page. `colon`: what goes between "Playing now" and the song in the link's preview.
export const TEXTS = {
  en: {
    title: "Listen together on Plume Music",
    head: "You are invited to a Jam",
    sub: "Open it in Plume Music: the same songs, at the same moment, each on your own device.",
    now: "Playing now",
    open: "Open in Plume Music",
    web: "Listen in the browser",
    none: "No Plume Music yet?",
    get: "Download Plume for Windows",
    how: "It is free. Install Plume Suite, then Plume Music in it, then come back to this link.",
    over: "This Jam is over",
    oversub: "The link is no longer valid. Ask your friend for a new one.",
    desc: "Open this link to join the Jam: the same songs, at the same moment, each on your own device.",
    colon: ": ",
  },
  fr: {
    title: "Écouter ensemble sur Plume Music",
    head: "Vous êtes invité à une Jam",
    sub: "Ouvrez-la dans Plume Music : les mêmes chansons, au même moment, chacun sur son appareil.",
    now: "En ce moment",
    open: "Ouvrir dans Plume Music",
    web: "Écouter dans le navigateur",
    none: "Pas encore Plume Music ?",
    get: "Télécharger Plume pour Windows",
    how: "C’est gratuit. Installez Plume Suite, puis Plume Music dedans, et revenez sur ce lien.",
    over: "Cette Jam est terminée",
    oversub: "Le lien n’est plus valable. Demandez-en un nouveau à votre ami.",
    desc: "Ouvrez ce lien pour rejoindre la Jam : les mêmes chansons, au même moment, chacun sur son appareil.",
    colon: " : ",
  },
  es: {
    title: "Escuchar juntos en Plume Music",
    head: "Te han invitado a una Jam",
    sub: "Ábrela en Plume Music: las mismas canciones, en el mismo momento, cada uno en su propio dispositivo.",
    now: "Sonando ahora",
    open: "Abrir en Plume Music",
    web: "Escuchar en el navegador",
    none: "¿Todavía no tienes Plume Music?",
    get: "Descargar Plume para Windows",
    how: "Es gratis. Instala Plume Suite, después Plume Music desde ella, y vuelve a este enlace.",
    over: "Esta Jam ha terminado",
    oversub: "El enlace ya no es válido. Pide uno nuevo a tu amigo.",
    desc: "Abre este enlace para unirte a la Jam: las mismas canciones, en el mismo momento, cada uno en su propio dispositivo.",
    colon: ": ",
  },
  de: {
    title: "Zusammen hören mit Plume Music",
    head: "Sie sind zu einer Jam eingeladen",
    sub: "Öffnen Sie sie in Plume Music: dieselben Songs im selben Moment, jeder auf seinem eigenen Gerät.",
    now: "Läuft gerade",
    open: "In Plume Music öffnen",
    web: "Im Browser hören",
    none: "Noch kein Plume Music?",
    get: "Plume für Windows herunterladen",
    how: "Es ist kostenlos. Installieren Sie Plume Suite, darin Plume Music, und öffnen Sie dann diesen Link erneut.",
    over: "Diese Jam ist vorbei",
    oversub: "Der Link ist nicht mehr gültig. Bitten Sie Ihren Freund um einen neuen.",
    desc: "Öffnen Sie diesen Link, um der Jam beizutreten: dieselben Songs im selben Moment, jeder auf seinem eigenen Gerät.",
    colon: ": ",
  },
  it: {
    title: "Ascolta insieme su Plume Music",
    head: "Hai ricevuto un invito a una Jam",
    sub: "Aprila in Plume Music: gli stessi brani, nello stesso momento, ognuno sul proprio dispositivo.",
    now: "In riproduzione",
    open: "Apri in Plume Music",
    web: "Ascolta nel browser",
    none: "Non hai ancora Plume Music?",
    get: "Scarica Plume per Windows",
    how: "È gratis. Installa Plume Suite, poi Plume Music al suo interno, quindi torna a questo link.",
    over: "Questa Jam è finita",
    oversub: "Il link non è più valido. Chiedine uno nuovo al tuo amico.",
    desc: "Apri questo link per partecipare alla Jam: gli stessi brani, nello stesso momento, ognuno sul proprio dispositivo.",
    colon: ": ",
  },
  pt: {
    title: "Ouvir juntos no Plume Music",
    head: "Você recebeu um convite para uma Jam",
    sub: "Abra no Plume Music: as mesmas músicas, no mesmo momento, cada um no seu próprio dispositivo.",
    now: "Tocando agora",
    open: "Abrir no Plume Music",
    web: "Ouvir no navegador",
    none: "Ainda não tem o Plume Music?",
    get: "Baixar o Plume para Windows",
    how: "É gratuito. Instale o Plume Suite, depois o Plume Music nele, e volte a este link.",
    over: "Esta Jam acabou",
    oversub: "O link não é mais válido. Peça um novo ao seu amigo.",
    desc: "Abra este link para entrar na Jam: as mesmas músicas, no mesmo momento, cada um no seu próprio dispositivo.",
    colon: ": ",
  },
  nl: {
    title: "Samen luisteren met Plume Music",
    head: "Je bent uitgenodigd voor een Jam",
    sub: "Open hem in Plume Music: dezelfde nummers, op hetzelfde moment, ieder op zijn eigen apparaat.",
    now: "Speelt nu",
    open: "Openen in Plume Music",
    web: "Luisteren in de browser",
    none: "Nog geen Plume Music?",
    get: "Plume voor Windows downloaden",
    how: "Het is gratis. Installeer Plume Suite, daarin Plume Music, en kom dan terug naar deze link.",
    over: "Deze Jam is voorbij",
    oversub: "De link is niet meer geldig. Vraag je vriend om een nieuwe.",
    desc: "Open deze link om mee te doen aan de Jam: dezelfde nummers, op hetzelfde moment, ieder op zijn eigen apparaat.",
    colon: ": ",
  },
  pl: {
    title: "Słuchajcie razem w Plume Music",
    head: "Masz zaproszenie do Jam",
    sub: "Otwórz go w Plume Music: te same utwory w tej samej chwili, każdy na swoim urządzeniu.",
    now: "Teraz gra",
    open: "Otwórz w Plume Music",
    web: "Słuchaj w przeglądarce",
    none: "Nie masz jeszcze Plume Music?",
    get: "Pobierz Plume dla Windows",
    how: "To nic nie kosztuje. Zainstaluj Plume Suite, a w nim Plume Music, i wróć do tego linku.",
    over: "Ten Jam się skończył",
    oversub: "Link nie jest już ważny. Poproś znajomego o nowy.",
    desc: "Otwórz ten link, aby dołączyć do Jam: te same utwory w tej samej chwili, każdy na swoim urządzeniu.",
    colon: ": ",
  },
  tr: {
    title: "Plume Music'te birlikte dinleyin",
    head: "Bir Jam'e davet edildiniz",
    sub: "Plume Music'te açın: aynı şarkılar, aynı anda, herkes kendi cihazında.",
    now: "Şimdi çalıyor",
    open: "Plume Music'te aç",
    web: "Tarayıcıda dinle",
    none: "Henüz Plume Music'iniz yok mu?",
    get: "Windows için Plume'u indir",
    how: "Ücretsizdir. Plume Suite'i, ardından onun içinden Plume Music'i yükleyin ve bu bağlantıya geri dönün.",
    over: "Bu Jam bitti",
    oversub: "Bağlantı artık geçerli değil. Arkadaşınızdan yenisini isteyin.",
    desc: "Jam'e katılmak için bu bağlantıyı açın: aynı şarkılar, aynı anda, herkes kendi cihazında.",
    colon: ": ",
  },
  ja: {
    title: "Plume Music で一緒に聴く",
    head: "Jam に招待されています",
    sub: "Plume Music で開いてください。同じ曲を同じタイミングで、それぞれのデバイスで聴けます。",
    now: "再生中",
    open: "Plume Music で開く",
    web: "ブラウザで聴く",
    none: "Plume Music をまだお持ちでないですか？",
    get: "Windows 版 Plume をダウンロード",
    how: "無料です。Plume Suite をインストールし、その中から Plume Music をインストールしてから、このリンクに戻ってください。",
    over: "この Jam は終了しました",
    oversub: "このリンクはもう無効です。友達に新しいリンクを頼んでください。",
    desc: "このリンクを開いて Jam に参加しましょう。同じ曲を同じタイミングで、それぞれのデバイスで聴けます。",
    colon: "：",
  },
  zh: {
    title: "在 Plume Music 上一起听",
    head: "你受邀加入一个 Jam",
    sub: "在 Plume Music 中打开：同样的歌曲，同一时刻，各自在自己的设备上播放。",
    now: "正在播放",
    open: "在 Plume Music 中打开",
    web: "在浏览器中收听",
    none: "还没有 Plume Music？",
    get: "下载 Windows 版 Plume",
    how: "完全免费。先安装 Plume Suite，再从中安装 Plume Music，然后回到此链接。",
    over: "此 Jam 已结束",
    oversub: "该链接已失效。请向朋友要一个新链接。",
    desc: "打开此链接加入 Jam：同样的歌曲，同一时刻，各自在自己的设备上播放。",
    colon: "：",
  },
};

export const LANGS = Object.keys(TEXTS);

/// The language of the page from the browser's `Accept-Language`: the first one it prefers that is written here.
/// Chinese is written in simplified characters only: like the apps, traditional Chinese goes to the next language.
export function pick(header) {
  if (typeof header !== "string") return "en";
  const asked = [];
  // (a real header is a few dozen characters: a long one is not read further)
  for (const part of header.slice(0, 512).split(",").slice(0, 32)) {
    const [tag, ...params] = part.trim().toLowerCase().replace(/_/g, "-").split(";");
    let q = 1;
    for (const p of params) {
      // a weight that is not one (q=abc, q=1.5) leaves the language out
      const m = /^\s*q\s*=(.*)$/.exec(p);
      if (m) q = /^(0(\.\d{0,3})?|1(\.0{0,3})?)$/.test(m[1].trim()) ? Number(m[1]) : -1;
    }
    if (q > 0 && /^[a-z]{1,8}(-[a-z0-9]{1,8})*$/.test(tag)) asked.push({ tag, q, i: asked.length });
  }
  asked.sort((a, b) => b.q - a.q || a.i - b.i);
  for (const { tag } of asked) {
    const [lang, ...rest] = tag.split("-");
    if (lang === "zh") {
      if (rest.some((s) => ["hant", "tw", "hk", "mo"].includes(s))) continue;
      return "zh";
    }
    if (Object.hasOwn(TEXTS, lang)) return lang;
  }
  return "en";
}

export function esc(s) {
  return String(s).replace(/[&<>"'`]/g, (c) => `&#${c.charCodeAt(0)};`);
}

/// `code`: null when there is no such Jam (any more). `song`: only when the host shows it on the link. `lang`: one of
/// `LANGS` (anything else: English).
export function invite({ code, song, origin, lang }) {
  const l = typeof lang === "string" && Object.hasOwn(TEXTS, lang) ? lang : "en";
  const t = TEXTS[l];
  const line = song ? `${song.title}${song.artist ? ` · ${song.artist}` : ""}` : "";
  const desc = line ? `${t.now}${t.colon}${line}` : code ? t.desc : t.oversub;
  const playing = song
    ? `<p class="song"><small>${t.now}</small><b>${esc(song.title)}</b>${song.artist ? `<span>${esc(song.artist)}</span>` : ""}</p>\n`
    : "";
  const body = code
    ? `<h1>${t.head}</h1>
<p class="sub">${t.sub}</p>
${playing}<a class="go" href="plume-music://jam/${code}" rel="noreferrer">${t.open}</a>
<a class="web" href="${PLAYER}${code}" rel="noreferrer">${t.web}</a>
<p class="none">${t.none} <a href="${DOWNLOAD}" rel="noreferrer">${t.get}</a></p>
<p class="fine">${t.how}</p>`
    : `<h1>${t.over}</h1>
<p class="sub">${t.oversub}</p>
<a class="go alt" href="${DOWNLOAD}" rel="noreferrer">${t.get}</a>`;
  return `<!doctype html>
<html lang="${l === "zh" ? "zh-Hans" : l}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta name="robots" content="noindex, nofollow">
<meta name="color-scheme" content="dark light">
<meta name="theme-color" content="#fb3e6e">
<title>${t.title}</title>
<meta name="description" content="${esc(desc)}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Plume Music">
<meta property="og:title" content="${t.title}">
<meta property="og:description" content="${esc(desc)}">
<meta property="og:image" content="${esc(origin)}/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Plume Music">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" type="image/png" href="/icon.png">
<link rel="stylesheet" href="/jam.css">
</head>
<body>
<main>
<img class="logo" src="/icon.png" width="96" height="96" alt="Plume Music">
${body}
</main>
</body>
</html>
`;
}
