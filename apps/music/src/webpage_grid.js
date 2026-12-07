  // the page's song list: of its grids, the one that says it has the most rows (then: draws the most)
  const theGrid = () => {
    const gs = [...document.querySelectorAll('[role="grid"],[role="treegrid"]')].filter(g => g.querySelector('[role="row"][aria-rowindex]'));
    if (!gs.length) return null;
    const n = g => parseInt(g.getAttribute('aria-rowcount'), 10) || 0;
    gs.sort((a, b) => n(b) - n(a) || b.querySelectorAll('[role="row"]').length - a.querySelectorAll('[role="row"]').length);
    return gs[0];
  };
  // the box that scrolls it (or the page)
  const scroller = g => {
    let s = g.parentElement;
    while (s && !(s.scrollHeight > s.clientHeight + 20 && /(auto|scroll|overlay)/.test(getComputedStyle(s).overflowY))) s = s.parentElement;
    return s || document.scrollingElement;
  };
