/* Plume Viewer, the viewer page: how a typed secret is tried (kept apart so it can be tested with Node alone).
 *
 * A one-time code is 8 letters and digits; a permanent password is anything of 8 characters or more, so it can look
 * exactly like a code ("monchat1"). Such a secret is sent signed both ways in one offer: as a code, and as the
 * password when the PC has one. The PC takes whichever is right, and one wrong try counts once.
 * Spaces before and after are dropped, here and on the PC when the password is set.
 */
'use strict';
// eslint-disable-next-line no-unused-vars
function secretPlan(secret, modes) {
  const s = String(secret || '').trim();
  const norm = s.toLowerCase().replace(/[\s-]/g, '');
  const codeLike = /^[a-z0-9]{8}$/.test(norm);
  const hasPassword = (modes || []).includes('password');
  if (!hasPassword) return { secret: s, modes: codeLike ? ['code'] : [] };
  if (!codeLike) return { secret: s, modes: ['password'] };
  // capitals: more likely a password (codes are shown in small letters, and read either way)
  return { secret: s, modes: /[A-Z]/.test(s) ? ['password', 'code'] : ['code', 'password'] };
}
if (typeof module !== 'undefined') module.exports = { secretPlan };
