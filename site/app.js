(() => {
  const AR = window.NOXEN_AR || {};
  const html = document.documentElement;
  const nodes = [...document.querySelectorAll('[data-i]')];
  const en = new Map(nodes.map(n => [n, n.innerHTML]));
  const langBtn = document.getElementById('lang');
  let lang = localStorage.getItem('noxen-lang') || ((navigator.language || '').startsWith('ar') ? 'ar' : 'en');
  let ota = null;

  function apply() {
    const ar = lang === 'ar';
    html.lang = lang;
    html.dir = ar ? 'rtl' : 'ltr';
    for (const n of nodes) {
      const k = n.dataset.i;
      n.innerHTML = ar && AR[k] ? AR[k] : en.get(n);
    }
    langBtn.textContent = ar ? 'English' : 'العربية';
    showOta();
  }
  langBtn.addEventListener('click', () => {
    lang = lang === 'ar' ? 'en' : 'ar';
    localStorage.setItem('noxen-lang', lang);
    apply();
  });

  // the newest release, from the update manifest the tablet reads too
  function showOta() {
    const ver = document.getElementById('ota-ver');
    const notes = document.getElementById('ota-notes');
    if (!ota) { ver.textContent = lang === 'ar' ? AR['ot.checking'] : 'checking...'; return; }
    if (ota.version) {
      ver.textContent = 'NOXEN OS ' + ota.version;
      document.getElementById('ver').textContent = ota.version;
      if (ota.notes) notes.textContent = ota.notes;
    } else {
      ver.textContent = lang === 'ar' ? AR['ot.soon'] : 'first release coming soon';
    }
  }
  fetch('ota/stable/manifest.json', {cache: 'no-store'})
    .then(r => r.ok ? r.json() : {})
    .catch(() => ({}))
    .then(m => { ota = {version: m.version && m.version !== '0.0.0' ? m.version : null, notes: m.notes}; showOta(); });

  // feature groups
  const tabs = document.querySelectorAll('#ftabs button');
  for (const t of tabs) t.addEventListener('click', () => {
    tabs.forEach(b => b.classList.toggle('on', b === t));
    document.querySelectorAll('.panel').forEach(p => p.classList.toggle('on', p.dataset.panel === t.dataset.tab));
  });

  // mobile menu
  const links = document.getElementById('links');
  document.getElementById('burger').addEventListener('click', () => links.classList.toggle('open'));
  links.addEventListener('click', e => { if (e.target.tagName === 'A') links.classList.remove('open'); });

  // header shadow once scrolled
  const nav = document.querySelector('.nav');
  const onScroll = () => nav.classList.toggle('scrolled', scrollY > 10);
  addEventListener('scroll', onScroll, {passive: true}); onScroll();

  // reveal on scroll, and the counters
  const count = el => {
    const end = +el.dataset.count, t0 = performance.now();
    const step = t => { const k = Math.min(1, (t - t0) / 1100); el.textContent = Math.round(end * (1 - Math.pow(1 - k, 3))); if (k < 1) requestAnimationFrame(step); };
    requestAnimationFrame(step);
  };
  const io = new IntersectionObserver(es => {
    for (const e of es) if (e.isIntersecting) {
      e.target.classList.add('in');
      e.target.querySelectorAll('[data-count]').forEach(count);
      io.unobserve(e.target);
    }
  }, {threshold: 0.12});
  document.querySelectorAll('.reveal, .bars').forEach(el => io.observe(el));

  // copy buttons on commands
  for (const c of document.querySelectorAll('code.copy')) {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'cp';
    b.innerHTML = '<svg><use href="assets/icons.svg#copy"/></svg>';
    b.addEventListener('click', () => navigator.clipboard.writeText(c.textContent).then(() => {
      b.classList.add('done'); setTimeout(() => b.classList.remove('done'), 1200);
    }));
    const box = c.closest('pre') || c.parentElement;
    box.classList.add('has-cp');
    box.appendChild(b);
  }

  // screenshots full size
  const lb = document.getElementById('lb'), lbImg = lb.querySelector('img');
  document.querySelectorAll('.gallery img, .tablet img').forEach(i => i.addEventListener('click', () => {
    lbImg.src = i.src; lbImg.alt = i.alt; lb.hidden = false;
  }));
  lb.addEventListener('click', () => { lb.hidden = true; });
  addEventListener('keydown', e => { if (e.key === 'Escape') lb.hidden = true; });

  // a soft light that follows the pointer on the cards
  document.addEventListener('pointermove', e => {
    const c = e.target.closest && e.target.closest('.card');
    if (!c) return;
    const r = c.getBoundingClientRect();
    c.style.setProperty('--mx', (e.clientX - r.left) + 'px');
    c.style.setProperty('--my', (e.clientY - r.top) + 'px');
  });

  apply();
})();
