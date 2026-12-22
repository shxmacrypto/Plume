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

if (typeof module !== 'undefined') module.exports = { searchCheck, searchEncode, searchFill, searchName, searchFromSite, SEARCH_MAX };
