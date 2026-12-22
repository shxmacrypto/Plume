/* ---------- Démarrage ---------- */
$('reload').innerHTML = I.reload;
applyLang();
const U0 = window.U;
window.U = (s) => { U0(s); if (!splashDone) setTimeout(endSplash, Math.max(0, 850 - (performance.now() - t0))); };
// normally ended by the first state (above); never before it, or somebody known would be taken for a newcomer
(function late() { setTimeout(() => ('onboarded' in C() ? endSplash() : late()), 3000); })();
send('ov', { v: true }); // cache la page restaurée derrière l'écran de démarrage
sendOvr();
send('ready');
