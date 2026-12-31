/* ===== Moteur de recherche personnalisé : fonctions pures (tests : tests/search.test.js) =====
   Mêmes règles que search.rs (check_custom), qui revérifie l'adresse avant chaque recherche. */
const SEARCH_MAX = 2048;

// '' si l'adresse est acceptée, sinon la raison : empty, long, space, scheme, none, twice, cred, host
function searchCheck(url) {
  const u = String(url == null ? '' : url).replace(/^[\s]+|[\s]+$/g, '');
  if (!u) return 'empty';
  if (new TextEncoder().encode(u).length > SEARCH_MAX) return 'long';
  if (/[\s\u0000-\u001f\u007f-\u009f]/.test(u)) return 'space';
  const m = /^https?:\/\//i.exec(u);
  if (!m) return 'scheme';
  const authority = u.slice(m[0].length).split(/[/?#]/)[0];
  if (authority.includes('@') || authority.includes('\\')) return 'cred';
  const n = u.split('%s').length - 1;
  if (n === 0) return 'none';
  if (n > 1) return 'twice';
  if (authority.includes('%s') || !authority || authority.startsWith(':')) return 'host';
  return '';
}

// les mots cherchés dans le modèle (comme search.rs : « + » pour l'espace dans la requête, %20 ailleurs)
function searchEncode(q, inQuery) {
  let out = '';
  for (const b of new TextEncoder().encode(q)) {
    const c = String.fromCharCode(b);
    if (/[A-Za-z0-9\-_.~]/.test(c)) out += c;
    else if (b === 32 && inQuery) out += '+';
    else out += '%' + b.toString(16).toUpperCase().padStart(2, '0');
  }
  return out;
}
function searchFill(tpl, q) {
  const i = tpl.indexOf('%s');
  if (i < 0) return tpl + searchEncode(q, true);
  return tpl.slice(0, i) + searchEncode(q, tpl.slice(0, i).includes('?')) + tpl.slice(i + 2);
}

// nom affiché : celui donné (40 caractères au plus), sinon le nom du site
function searchName(name, url) {
  const n = String(name || '').trim().slice(0, 40);
  if (n) return n;
  try { return new URL(String(url).trim()).hostname.replace(/^www\./, ''); } catch { return ''; }
}

// « Ajouter la recherche de ce site » : le modèle d'une description OpenSearch (<Url type="text/html"
// template="…{searchTerms}…">) devient une adresse avec %s. Refusé (null) si : autre paramètre obligatoire,
// adresse invalide, ou autre site que la page ouverte (même nom de site, au www. près, ou un de ses sous-domaines).
function searchFromSite(template, pageUrl) {
  if (typeof template !== 'string' || !template.includes('{searchTerms}')) return null;
  let t = template.trim().replace('{searchTerms}', '%s');
  t = t.replace(/\{[A-Za-z:]+\?\}/g, ''); // paramètres facultatifs : laissés vides
  if (/[{}]/.test(t)) return null; // un autre paramètre obligatoire : on ne sait pas le remplir
  let abs;
  try { abs = new URL(t.replace('%s', 'PLUMEQ'), pageUrl); } catch { return null; }
  const out = abs.href.replace('PLUMEQ', '%s');
  if (searchCheck(out)) return null;
  let page;
  try { page = new URL(pageUrl); } catch { return null; }
  if (!/^https?:$/.test(page.protocol)) return null;
  const a = abs.hostname.replace(/^www\./, ''), b = page.hostname.replace(/^www\./, '');
  if (a !== b && !a.endsWith('.' + b) && !b.endsWith('.' + a)) return null;
  if (page.protocol === 'https:' && abs.protocol !== 'https:') return null; // jamais d'une page sûre vers http
  return out;
}

// Is what is typed in the address bar an address, a file of this PC, or words to search? The same rules and the same cases as
// address.rs, which decides when Enter is pressed.
function isAddress(typed) {
  let s = String(typed == null ? '' : typed).trim();
  const file = (x) => /^([a-z]:[\\/]|\\\\[a-z0-9])/i.test(x);
  const authority = (x) => x.split(/[/?#]/)[0];
  const label = (l) => /^[\p{L}\p{N}\u0080-\u{10ffff}_-]+$/u.test(l);
  const ip4 = (h) => /^\d+(\.\d+){3}$/.test(h) && h.split('.').every((n) => n.length < 4 && +n < 256 && (n === '0' || n[0] !== '0'));
  const dotted = (h) => { h = h.replace(/\.$/, ''); return h.includes('.') && h.split('.').every(label) && (/[^\d.]/.test(h) || ip4(h)); };
  if (/^".*"$/.test(s) && file(s.slice(1, -1))) s = s.slice(1, -1);
  if (file(s) || s.startsWith('file:') || /^about:\S*$/.test(s)) return true;
  const k = s.indexOf('://');
  if (k >= 0) {
    const name = s.slice(0, k).replace(/^view-source:/, ''), to = authority(s.slice(k + 3));
    if (/^[a-z][a-z0-9+-]*$/i.test(name) && !(/^https?$/i.test(name) && (!to || /\s/.test(to)))) return true;
  }
  const a = authority(s);
  if (!a || /\s/.test(s)) return false;
  const p = /^(.+):\d+$/.exec(a), name = p ? p[1] : a;
  const v6 = /^\[([^\]]*)/.exec(a), h = (v6 ? v6[1] : a.split(':')[0]).toLowerCase();
  if (h === 'localhost' || /\.(localhost|local)$/.test(h) || h === '::1' || (ip4(h) && /^(127|10|192\.168|172\.(1[6-9]|2\d|3[01]))\.|^0\.0\.0\.0$/.test(h))) return true;
  if (p && !name.includes('.') && label(name)) return true;
  const at = name.lastIndexOf('@');
  if (at >= 0) return name.slice(0, at).includes(':') && dotted(name.slice(at + 1));
  return dotted(name) || (label(name) && s.includes('/') && s.includes('.')) || /^\[.*\]$/.test(name);
}

if (typeof module !== 'undefined') module.exports = { isAddress, searchCheck, searchEncode, searchFill, searchName, searchFromSite, SEARCH_MAX };
