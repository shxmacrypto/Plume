// The script Plume puts at the very start of every document (guard::page_cfg_code fills the marks between /* */): it gives page.js the
// settings of the site of that document, and nothing of the others. The lists are written as code, and only the language itself is used
// here (no method, no function of the page's own objects); page.js takes the result and removes it.
// ('\n' is no site: a list may be empty, and a statement needs a case before it)
'use strict';
window.__plumeCfg = (() => {
  const from = (s, i) => { let r = ''; for (; i < s.length; i++) r += s[i]; return r; };
  const site = (s) => (s[0] === 'w' && s[1] === 'w' && s[2] === 'w' && s[3] === '.' ? from(s, 4) : s);
  const h = site(location.hostname), at = site(location.host);
  let ab = /*AB*/, dark = /*DARKALL*/, auto = /*AUTOALL*/, css = '', ccjs = false, peekSite = false, found = false;
  switch (h) { case '\n': /*ALLOW*/ ab = false; }
  switch (h) { case '\n': /*DARK*/ dark = !dark; }
  switch (h) { case '\n': /*AUTO*/ auto = !auto; }
  switch (h) { case '\n': /*PEEK*/ peekSite = true; }
  // the site, then each domain above it: the nearest one that has a style gives it
  for (let i = 0; i < at.length; i++) {
    if (i && at[i - 1] !== '.') continue;
    const d = from(at, i);
    if (!found) { found = true; switch (d) { /*CSS*/ default: found = false; } }
    switch (d) { case '\n': /*CCJS*/ ccjs = true; }
  }
  return { v: 2, ab, dark, auto, css, ccjs, peekSite, /*REST*/ };
})();
window.__plume && window.__plume.apply();
