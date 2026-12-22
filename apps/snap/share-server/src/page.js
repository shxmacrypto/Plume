// The page behind a link, and the tags which make Discord show the picture or play the video. Everything is escaped, the
// texts are in the language of the browser (eleven, like the apps; English when none of them is asked for). Its small
// script (public/snap.js) only copies the link, reports, and writes the date in local time.

const DOWNLOAD = "https://github.com/shxmacrypto/plume/releases/latest/download/PlumeSetup.exe";

/// `{t}`: "6 days"; `{d}`: "29 December 2026".
export const TEXTS = {
  en: {
    photo: "Screenshot", video: "Screen recording",
    desc: "Shared with Plume Snap. The link works until {d}.",
    left: "{t} left", full: "Open at full size",
    download: "Download", copy: "Copy link", copied: "Link copied",
    report: "Report", ask: "Report this file?", asksub: "For something illegal, or shared without the permission of the people in it. The report is anonymous.",
    yes: "Report", cancel: "Cancel", done: "Thank you, it was reported.", failed: "That did not work. Try again in a minute.",
    get: "Get Plume Snap, free for Windows",
    gone: "This link no longer works", gonesub: "What is shared with Plume Snap is removed after 7 days, or earlier by the person who shared it.",
    busy: "Too much traffic today", busysub: "Plume Snap runs on a free allowance and it is used up for today. The file is still here: come back tomorrow.",
    closed: "Sharing is closed for now", closedsub: "Plume Snap sharing is paused. Come back later.",
    rate: "Too fast", ratesub: "Wait a minute, then reload this page.",
  },
  fr: {
    photo: "Capture d’écran", video: "Enregistrement d’écran",
    desc: "Partagé avec Plume Snap. Le lien fonctionne jusqu’au {d}.",
    left: "Encore {t}", full: "Ouvrir en taille réelle",
    download: "Télécharger", copy: "Copier le lien", copied: "Lien copié",
    report: "Signaler", ask: "Signaler ce fichier ?", asksub: "Pour un contenu illégal, ou partagé sans l’accord des personnes concernées. Le signalement est anonyme.",
    yes: "Signaler", cancel: "Annuler", done: "Merci, c’est signalé.", failed: "Cela n’a pas fonctionné. Réessayez dans une minute.",
    get: "Obtenir Plume Snap, gratuit pour Windows",
    gone: "Ce lien n’est plus valable", gonesub: "Ce qui est partagé avec Plume Snap est supprimé après 7 jours, ou plus tôt par la personne qui l’a partagé.",
    busy: "Trop de visites aujourd’hui", busysub: "Plume Snap fonctionne avec un quota gratuit, épuisé pour aujourd’hui. Le fichier est toujours là : revenez demain.",
    closed: "Le partage est fermé pour le moment", closedsub: "Le partage de Plume Snap est en pause. Revenez plus tard.",
    rate: "Trop rapide", ratesub: "Attendez une minute, puis rechargez cette page.",
  },
  es: {
    photo: "Captura de pantalla", video: "Grabación de pantalla",
    desc: "Compartido con Plume Snap. El enlace funciona hasta el {d}.",
    left: "Disponible durante {t}", full: "Abrir a tamaño completo",
    download: "Descargar", copy: "Copiar enlace", copied: "Enlace copiado",
    report: "Denunciar", ask: "¿Denunciar este archivo?", asksub: "Por contenido ilegal o compartido sin el permiso de las personas que aparecen. La denuncia es anónima.",
    yes: "Denunciar", cancel: "Cancelar", done: "Gracias, se ha denunciado.", failed: "No ha funcionado. Inténtalo de nuevo en un minuto.",
    get: "Obtener Plume Snap, gratis para Windows",
    gone: "Este enlace ya no es válido", gonesub: "Lo que se comparte con Plume Snap se elimina a los 7 días, o antes si lo hace quien lo compartió.",
    busy: "Demasiadas visitas hoy", busysub: "Plume Snap usa una cuota gratuita que hoy se ha agotado. El archivo sigue aquí: vuelve mañana.",
    closed: "El uso compartido está cerrado por ahora", closedsub: "El uso compartido de Plume Snap está en pausa. Vuelve más tarde.",
    rate: "Demasiado rápido", ratesub: "Espera un minuto y vuelve a cargar esta página.",
  },
  de: {
    photo: "Bildschirmfoto", video: "Bildschirmaufnahme",
    desc: "Geteilt mit Plume Snap. Der Link funktioniert bis zum {d}.",
    left: "Noch {t}", full: "In voller Größe öffnen",
    download: "Herunterladen", copy: "Link kopieren", copied: "Link kopiert",
    report: "Melden", ask: "Diese Datei melden?", asksub: "Bei illegalen Inhalten oder wenn sie ohne Einwilligung der gezeigten Personen geteilt wurde. Die Meldung ist anonym.",
    yes: "Melden", cancel: "Abbrechen", done: "Danke, die Datei wurde gemeldet.", failed: "Das hat nicht geklappt. Versuchen Sie es in einer Minute erneut.",
    get: "Plume Snap holen, kostenlos für Windows",
    gone: "Dieser Link ist nicht mehr gültig", gonesub: "Mit Plume Snap geteilte Dateien werden nach 7 Tagen gelöscht, oder früher von der Person, die sie geteilt hat.",
    busy: "Heute zu viele Aufrufe", busysub: "Plume Snap nutzt ein kostenloses Kontingent, das für heute aufgebraucht ist. Die Datei ist noch da: Kommen Sie morgen wieder.",
    closed: "Das Teilen ist zurzeit geschlossen", closedsub: "Das Teilen mit Plume Snap macht gerade Pause. Kommen Sie später wieder.",
    rate: "Zu schnell", ratesub: "Warten Sie eine Minute und laden Sie diese Seite dann neu.",
  },
  it: {
    photo: "Schermata", video: "Registrazione dello schermo",
    desc: "Condiviso con Plume Snap. Il link funziona fino al {d}.",
    left: "Disponibile ancora per {t}", full: "Apri a grandezza naturale",
    download: "Scarica", copy: "Copia link", copied: "Link copiato",
    report: "Segnala", ask: "Segnalare questo file?", asksub: "Per contenuti illegali o condivisi senza il permesso delle persone ritratte. La segnalazione è anonima.",
    yes: "Segnala", cancel: "Annulla", done: "Grazie, il file è stato segnalato.", failed: "Non ha funzionato. Riprova tra un minuto.",
    get: "Ottieni Plume Snap, gratis per Windows",
    gone: "Questo link non è più valido", gonesub: "Ciò che si condivide con Plume Snap viene eliminato dopo 7 giorni, o prima da chi l’ha condiviso.",
    busy: "Troppe visite oggi", busysub: "Plume Snap usa una quota gratuita, esaurita per oggi. Il file è ancora qui: torna domani.",
    closed: "La condivisione è chiusa per ora", closedsub: "La condivisione di Plume Snap è in pausa. Torna più tardi.",
    rate: "Troppo veloce", ratesub: "Aspetta un minuto, poi ricarica questa pagina.",
  },
  pt: {
    photo: "Captura de tela", video: "Gravação de tela",
    desc: "Compartilhado com o Plume Snap. O link funciona até {d}.",
    left: "Disponível por mais {t}", full: "Abrir em tamanho real",
    download: "Baixar", copy: "Copiar link", copied: "Link copiado",
    report: "Denunciar", ask: "Denunciar este arquivo?", asksub: "Por conteúdo ilegal ou compartilhado sem a permissão das pessoas que aparecem nele. A denúncia é anônima.",
    yes: "Denunciar", cancel: "Cancelar", done: "Obrigado, o arquivo foi denunciado.", failed: "Não funcionou. Tente de novo em um minuto.",
    get: "Obter o Plume Snap, grátis para Windows",
    gone: "Este link não é mais válido", gonesub: "O que é compartilhado com o Plume Snap é excluído após 7 dias, ou antes por quem compartilhou.",
    busy: "Visitas demais hoje", busysub: "O Plume Snap usa uma cota gratuita, que acabou por hoje. O arquivo continua aqui: volte amanhã.",
    closed: "O compartilhamento está fechado por enquanto", closedsub: "O compartilhamento do Plume Snap está em pausa. Volte mais tarde.",
    rate: "Rápido demais", ratesub: "Espere um minuto e recarregue esta página.",
  },
  nl: {
    photo: "Schermafbeelding", video: "Schermopname",
    desc: "Gedeeld met Plume Snap. De link werkt tot {d}.",
    left: "Nog {t}", full: "Openen op volledige grootte",
    download: "Downloaden", copy: "Link kopiëren", copied: "Link gekopieerd",
    report: "Melden", ask: "Dit bestand melden?", asksub: "Voor iets illegaals, of iets dat zonder toestemming van de mensen erin is gedeeld. De melding is anoniem.",
    yes: "Melden", cancel: "Annuleren", done: "Bedankt, het is gemeld.", failed: "Dat is niet gelukt. Probeer het over een minuut opnieuw.",
    get: "Plume Snap ophalen, gratis voor Windows",
    gone: "Deze link is niet meer geldig", gonesub: "Wat met Plume Snap wordt gedeeld, wordt na 7 dagen verwijderd, of eerder door degene die het deelde.",
    busy: "Te veel bezoeken vandaag", busysub: "Plume Snap werkt met een gratis tegoed en dat is voor vandaag op. Het bestand is er nog: kom morgen terug.",
    closed: "Delen is voorlopig gesloten", closedsub: "Delen met Plume Snap is gepauzeerd. Kom later terug.",
    rate: "Te snel", ratesub: "Wacht een minuut en laad deze pagina dan opnieuw.",
  },
  pl: {
    photo: "Zrzut ekranu", video: "Nagranie ekranu",
    desc: "Udostępniono w Plume Snap. Link działa do {d}.",
    left: "Pozostało: {t}", full: "Otwórz w pełnym rozmiarze",
    download: "Pobierz", copy: "Kopiuj link", copied: "Skopiowano link",
    report: "Zgłoś", ask: "Zgłosić ten plik?", asksub: "Jeśli treść jest nielegalna lub udostępniona bez zgody widocznych na niej osób. Zgłoszenie jest anonimowe.",
    yes: "Zgłoś", cancel: "Anuluj", done: "Dziękujemy, plik został zgłoszony.", failed: "Nie udało się. Spróbuj ponownie za minutę.",
    get: "Pobierz Plume Snap, za darmo dla Windows",
    gone: "Ten link nie jest już ważny", gonesub: "Pliki udostępnione w Plume Snap są usuwane po 7 dniach albo wcześniej przez osobę, która je udostępniła.",
    busy: "Dziś jest zbyt duży ruch", busysub: "Plume Snap korzysta z darmowego limitu, który na dziś się wyczerpał. Plik nadal tu jest: wróć jutro.",
    closed: "Udostępnianie jest na razie zamknięte", closedsub: "Udostępnianie w Plume Snap jest wstrzymane. Wróć później.",
    rate: "Za szybko", ratesub: "Odczekaj minutę i odśwież tę stronę.",
  },
  tr: {
    photo: "Ekran görüntüsü", video: "Ekran kaydı",
    desc: "Plume Snap ile paylaşıldı. Bağlantının son günü: {d}.",
    left: "Kalan süre: {t}", full: "Tam boyutta aç",
    download: "İndir", copy: "Bağlantıyı kopyala", copied: "Bağlantı kopyalandı",
    report: "Bildir", ask: "Bu dosya bildirilsin mi?", asksub: "Yasa dışı içerik veya içindeki kişilerin izni olmadan paylaşılan bir şey için. Bildirim anonimdir.",
    yes: "Bildir", cancel: "Vazgeç", done: "Teşekkürler, dosya bildirildi.", failed: "İşe yaramadı. Bir dakika sonra yeniden deneyin.",
    get: "Plume Snap’i edinin, Windows için ücretsiz",
    gone: "Bu bağlantı artık geçerli değil", gonesub: "Plume Snap ile paylaşılanlar 7 gün sonra ya da paylaşan kişi tarafından daha önce silinir.",
    busy: "Bugün çok fazla ziyaret var", busysub: "Plume Snap ücretsiz bir kotayla çalışır ve bugünlük kota doldu. Dosya hâlâ burada: yarın yeniden gelin.",
    closed: "Paylaşım şimdilik kapalı", closedsub: "Plume Snap paylaşımı duraklatıldı. Daha sonra yeniden gelin.",
    rate: "Çok hızlı", ratesub: "Bir dakika bekleyin, sonra bu sayfayı yenileyin.",
  },
  ja: {
    photo: "スクリーンショット", video: "画面の録画",
    desc: "Plume Snap で共有されました。リンクの有効期限：{d}",
    left: "残り {t}", full: "原寸で開く",
    download: "ダウンロード", copy: "リンクをコピー", copied: "リンクをコピーしました",
    report: "報告", ask: "このファイルを報告しますか？", asksub: "違法な内容や、写っている人の許可なく共有されたものが対象です。報告は匿名です。",
    yes: "報告する", cancel: "キャンセル", done: "ありがとうございます。報告しました。", failed: "うまくいきませんでした。1 分後にもう一度お試しください。",
    get: "Plume Snap を入手（Windows 用、無料）",
    gone: "このリンクはもう無効です", gonesub: "Plume Snap で共有したものは、7 日後に、または共有した人がそれより早く削除します。",
    busy: "本日はアクセスが多すぎます", busysub: "Plume Snap は無料枠で動いており、本日分を使い切りました。ファイルは残っています。明日もう一度お越しください。",
    closed: "共有は現在停止中です", closedsub: "Plume Snap の共有は一時停止しています。後でもう一度お越しください。",
    rate: "アクセスが速すぎます", ratesub: "1 分待ってから、このページを再読み込みしてください。",
  },
  zh: {
    photo: "屏幕截图", video: "屏幕录像",
    desc: "通过 Plume Snap 分享。链接有效期至 {d}。",
    left: "剩余 {t}", full: "以原始大小打开",
    download: "下载", copy: "复制链接", copied: "链接已复制",
    report: "举报", ask: "要举报此文件吗？", asksub: "适用于违法内容，或未经画面中的人同意而分享的内容。举报是匿名的。",
    yes: "举报", cancel: "取消", done: "谢谢，已举报。", failed: "操作未成功。请一分钟后再试。",
    get: "获取 Plume Snap，Windows 版免费",
    gone: "此链接已失效", gonesub: "通过 Plume Snap 分享的内容会在 7 天后删除，分享者也可以提前删除。",
    busy: "今天访问量过大", busysub: "Plume Snap 使用免费额度运行，今天的额度已用完。文件仍在这里：请明天再来。",
    closed: "分享功能暂时关闭", closedsub: "Plume Snap 的分享功能已暂停。请稍后再来。",
    rate: "操作过快", ratesub: "请等一分钟，然后刷新此页面。",
  },
};

export const LANGS = Object.keys(TEXTS);

/// The language of the page from the browser's `Accept-Language`: the first one it prefers that is written here (the same
/// rule as Plume Music Jam's page). Traditional Chinese is not written: it goes to the next language.
export function pick(header) {
  if (typeof header !== "string") return "en";
  const asked = [];
  for (const part of header.slice(0, 512).split(",").slice(0, 32)) {
    const [tag, ...params] = part.trim().toLowerCase().replace(/_/g, "-").split(";");
    let q = 1;
    for (const p of params) {
      const m = /^\s*q\s*=(.*)$/.exec(p);
      if (m) q = /^(0(\.\d{0,3})?|1(\.0{0,3})?)$/.test(m[1].trim()) ? Number(m[1]) : -1;
    }
    if (q > 0 && /^[a-z]{1,8}(-[a-z0-9]{1,8})*$/.test(tag)) asked.push({ tag, q, i: asked.length });
  }
  asked.sort((a, b) => b.q - a.q || a.i - b.i);
  for (const { tag } of asked) {
    const [lang, ...rest] = tag.split("-");
    if (lang === "zh" && rest.some((s) => ["hant", "tw", "hk", "mo"].includes(s))) continue;
    if (Object.hasOwn(TEXTS, lang)) return lang;
  }
  return "en";
}

export function esc(s) {
  return String(s).replace(/[&<>"'`]/g, (c) => `&#${c.charCodeAt(0)};`);
}

const locale = (lang) => ({ pt: "pt-BR", zh: "zh-CN", en: "en-GB" })[lang] || lang;

// one, a few (Polish: 2 to 4, 22 to 24…), many. Written here: the engine says "7 dób" in Polish, which nobody does.
const UNITS = {
  en: { day: ["day", "days"], hour: ["hour", "hours"], minute: ["minute", "minutes"] },
  fr: { day: ["jour", "jours"], hour: ["heure", "heures"], minute: ["minute", "minutes"] },
  es: { day: ["día", "días"], hour: ["hora", "horas"], minute: ["minuto", "minutos"] },
  de: { day: ["Tag", "Tage"], hour: ["Stunde", "Stunden"], minute: ["Minute", "Minuten"] },
  it: { day: ["giorno", "giorni"], hour: ["ora", "ore"], minute: ["minuto", "minuti"] },
  pt: { day: ["dia", "dias"], hour: ["hora", "horas"], minute: ["minuto", "minutos"] },
  nl: { day: ["dag", "dagen"], hour: ["uur", "uur"], minute: ["minuut", "minuten"] },
  pl: { day: ["dzień", "dni", "dni"], hour: ["godzina", "godziny", "godzin"], minute: ["minuta", "minuty", "minut"] },
  tr: { day: ["gün"], hour: ["saat"], minute: ["dakika"] },
  ja: { day: ["日"], hour: ["時間"], minute: ["分"] },
  zh: { day: ["天"], hour: ["小时"], minute: ["分钟"] },
};

/// "6 days", "23 hours", "12 minutes": what is left, rounded to the nearest day above one, down below it.
export function remaining(ms, lang) {
  const [n, unit] = ms >= 86_400_000 ? [Math.round(ms / 86_400_000), "day"] : ms >= 3_600_000 ? [Math.floor(ms / 3_600_000), "hour"] : [Math.max(1, Math.floor(ms / 60_000)), "minute"];
  const words = UNITS[lang][unit];
  const few = n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14);
  return `${n}\u00a0${words[Math.min(n === 1 ? 0 : few ? 1 : 2, words.length - 1)]}`;
}

/// "2.4 MB", in the way of the language.
export function weight(bytes, lang) {
  const [n, unit] = bytes >= 1e6 ? [bytes / 1e6, "MB"] : [Math.max(1, bytes / 1e3), "kB"];
  const text = new Intl.NumberFormat(locale(lang), { maximumFractionDigits: unit === "MB" ? 1 : 0 }).format(n);
  return `${text} ${lang === "fr" ? unit.replace("B", "o") : unit}`;
}

const clock = (seconds) => {
  const s = Math.max(1, Math.round(seconds));
  const two = (n) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
};

const EXT = { "image/png": "png", "image/jpeg": "jpg", "image/webp": "webp", "image/gif": "gif", "video/mp4": "mp4" };

/// The tags for the preview (docs.discord.com/developers/link-previews). A photo: `summary_large_image`, the large image.
/// A video: `video.other` with the file itself, its type and size, and its first frame as `og:image`, which is required.
function tags({ file: f, title, desc, link, src, still }) {
  const list = [
    ["og:site_name", "Plume Snap"],
    ["og:title", title],
    ["og:description", desc],
    ["og:url", link],
  ];
  if (f.type === "video/mp4") {
    const [w, h] = still.own ? [f.w, f.h] : [1200, 630];
    list.push(
      ["og:type", "video.other"],
      ["og:video", src], ["og:video:type", "video/mp4"], ["og:video:width", f.w], ["og:video:height", f.h],
      ["og:image", still.url], ["og:image:type", still.own ? "image/jpeg" : "image/png"], ["og:image:width", w], ["og:image:height", h], ["og:image:alt", title],
      ["twitter:card", "player"], ["twitter:player:stream", src], ["twitter:player:stream:content_type", "video/mp4"], ["twitter:player:width", f.w], ["twitter:player:height", f.h],
    );
  } else {
    list.push(
      ["og:image", src], ["og:image:type", f.type], ["og:image:width", f.w], ["og:image:height", f.h], ["og:image:alt", title],
      ["twitter:card", "summary_large_image"],
    );
  }
  return list.map(([k, v]) => `<meta ${k.startsWith("og:") ? "property" : "name"}="${k}" content="${esc(v)}">`).join("\n");
}

/// `file`: what ledger.js says of it, or null with `error` (gone, full, closed, rate).
export function page({ id, file: f, error, origin, lang, now }) {
  const l = Object.hasOwn(TEXTS, lang) ? lang : "en";
  const t = TEXTS[l];
  const fill = (s, v) => esc(s.replace(/\{[td]\}/, v));
  let head;
  let main;
  if (f) {
    const video = f.type === "video/mp4";
    const link = `${origin}/${id}`;
    const src = `${link}.${EXT[f.type]}`;
    const still = f.poster ? { own: true, url: `${link}.poster.jpg` } : { own: false, url: `${origin}/video.png` };
    const name = video ? t.video : t.photo;
    const title = `${name} · ${video ? clock(f.seconds) : `${f.w} × ${f.h}`}`;
    const date = new Intl.DateTimeFormat(locale(l), { dateStyle: "long", timeZone: "UTC" }).format(f.expires);
    head = `<title>${esc(title)} · Plume Snap</title>
${tags({ file: f, title, desc: t.desc.replace("{d}", date), link, src, still })}`;
    const media = video
      ? `<video controls playsinline preload="metadata" width="${f.w}" height="${f.h}" src="${esc(src)}"${f.poster ? ` poster="${esc(still.url)}"` : ""}></video>`
      : `<a href="${esc(src)}" title="${esc(t.full)}"><img src="${esc(src)}" width="${f.w}" height="${f.h}" alt="${esc(name)}"></a>`;
    main = `<main>
<figure>${media}</figure>
<section>
<div class="what">
<h1>${esc(name)}</h1>
<p>${video ? `${clock(f.seconds)} · ` : ""}${f.w} × ${f.h} · ${esc(weight(f.bytes, l))}</p>
</div>
<p class="left"><time datetime="${new Date(f.expires).toISOString()}">${fill(t.left, remaining(f.expires - now, l))}</time></p>
<div class="do">
<a class="go" href="${esc(src)}" download="plume-snap-${id.slice(0, 6)}.${EXT[f.type]}">${esc(t.download)}</a>
<button id="copy" type="button" hidden data-done="${esc(t.copied)}">${esc(t.copy)}</button>
<button id="report" class="quiet" type="button" hidden>${esc(t.report)}</button>
</div>
</section>
<p id="said" role="status"></p>
</main>
<dialog id="ask" aria-labelledby="asking" data-id="${id}" data-done="${esc(t.done)}" data-failed="${esc(t.failed)}">
<h2 id="asking">${esc(t.ask)}</h2>
<p>${esc(t.asksub)}</p>
<div class="do"><button id="yes" class="go" type="button">${esc(t.yes)}</button><button id="cancel" type="button">${esc(t.cancel)}</button></div>
</dialog>
<script src="/snap.js" defer></script>`;
  } else {
    const what = { gone: "gone", full: "busy", closed: "closed", rate: "rate" }[error] || "gone";
    head = `<title>${esc(t[what])} · Plume Snap</title>`;
    main = `<main class="none"><h1>${esc(t[what])}</h1><p>${esc(t[`${what}sub`])}</p></main>`;
  }
  return `<!doctype html>
<html lang="${l === "zh" ? "zh-Hans" : l}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow, noarchive">
<meta name="color-scheme" content="dark light">
<meta name="theme-color" content="#ff7a5c">
${head}
<link rel="icon" type="image/png" href="/icon.png">
<link rel="stylesheet" href="/snap.css">
</head>
<body>
<header><img src="/icon.png" width="36" height="36" alt=""><b>Plume Snap</b></header>
${main}
<footer><a href="${DOWNLOAD}" rel="noreferrer">${esc(t.get)}</a></footer>
</body>
</html>
`;
}
