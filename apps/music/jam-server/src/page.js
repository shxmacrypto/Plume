// The page behind an invite link: no script at all, everything escaped, English or French.

const DOWNLOAD = "https://github.com/shxmacrypto/plume/releases/latest/download/PlumeSetup.exe";

const EN = {
  title: "Listen together on Plume Music",
  head: "You are invited to a Jam",
  sub: "Open it in Plume Music: the same songs, at the same moment, each on your own PC.",
  now: "Playing now",
  open: "Open in Plume Music",
  none: "No Plume Music yet?",
  get: "Download Plume for Windows",
  how: "It is free. Install Plume Suite, then Plume Music in it, then come back to this link.",
  over: "This Jam is over",
  oversub: "The link is no longer valid. Ask your friend for a new one.",
  desc: "Open this link to join the Jam: the same songs, at the same moment, each on your own PC.",
};

const FR = {
  title: "Écouter ensemble sur Plume Music",
  head: "Vous êtes invité à une Jam",
  sub: "Ouvrez-la dans Plume Music : les mêmes chansons, au même moment, chacun sur son PC.",
  now: "En ce moment",
  open: "Ouvrir dans Plume Music",
  none: "Pas encore Plume Music ?",
  get: "Télécharger Plume pour Windows",
  how: "C’est gratuit. Installez Plume Suite, puis Plume Music dedans, et revenez sur ce lien.",
  over: "Cette Jam est terminée",
  oversub: "Le lien n’est plus valable. Demandez-en un nouveau à votre ami.",
  desc: "Ouvrez ce lien pour rejoindre la Jam : les mêmes chansons, au même moment, chacun sur son PC.",
};

export function esc(s) {
  return String(s).replace(/[&<>"'`]/g, (c) => `&#${c.charCodeAt(0)};`);
}

/// `code`: null when there is no such Jam (any more). `song`: only when the host shows it on the link.
export function invite({ code, song, origin, french }) {
  const t = french ? FR : EN;
  const line = song ? `${song.title}${song.artist ? ` · ${song.artist}` : ""}` : "";
  const desc = line ? `${t.now}: ${line}` : code ? t.desc : t.oversub;
  const playing = song
    ? `<p class="song"><small>${t.now}</small><b>${esc(song.title)}</b>${song.artist ? `<span>${esc(song.artist)}</span>` : ""}</p>\n`
    : "";
  const body = code
    ? `<h1>${t.head}</h1>
<p class="sub">${t.sub}</p>
${playing}<a class="go" href="plume-music://jam/${code}" rel="noreferrer">${t.open}</a>
<p class="none">${t.none} <a href="${DOWNLOAD}" rel="noreferrer">${t.get}</a></p>
<p class="fine">${t.how}</p>`
    : `<h1>${t.over}</h1>
<p class="sub">${t.oversub}</p>
<a class="go alt" href="${DOWNLOAD}" rel="noreferrer">${t.get}</a>`;
  return `<!doctype html>
<html lang="${french ? "fr" : "en"}">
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
