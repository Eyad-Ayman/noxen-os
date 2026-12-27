(() => {
  const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const html = document.documentElement, still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const save = (k, v) => { try { localStorage.setItem(k, v); } catch {} }, load = k => { try { return localStorage.getItem(k); } catch { return null; } };

  // English is in the page, Arabic beside it in data-ar
  const nodes = $$('[data-ar]').map(n => [n, n.innerHTML]);
  let lang = load('noxen-lang') || ((navigator.language || '').startsWith('ar') ? 'ar' : 'en');
  const say = (en, ar) => lang === 'ar' ? ar : en;

  // the download opens by itself once a version is released (pages.yml writes this file)
  fetch('ota/stable/manifest.json').then(r => r.ok ? r.json() : null).then(m => {
    if (!m || !m.version || m.version === '0.0.0') return;
    $('#dl b').textContent = m.version; $('#dl').hidden = false; $('#soon').hidden = true;
  }).catch(() => {});

  const clock = () => {
    const d = new Date(), l = lang === 'ar' ? 'ar-EG-u-nu-latn' : 'en-GB';
    $('#clock').textContent = d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
    $('#day').textContent = d.toLocaleDateString(l, { weekday: 'short', day: 'numeric', month: 'short' });
  };

  // the working tablet: lock, home, apps, home button
  const home = $('#home'), app = $('#app'), lock = $('#lock'), spots = $('#spots'), hint = $('#hint');
  // where each icon is on the picture of the home, in percent
  const PLACES = [['youtube', 11, 51.2, 'YouTube', 'يوتيوب'], ['store', 26.6, 51.2, 'Store', 'المتجر'], ['settings', 42.2, 51.2, 'Settings', 'الإعدادات'], ['studio', 89.1, 51.2, 'Studio', 'ستوديو'],
    ['files', 24.1, 94.9, 'Files', 'الملفات'], ['camera', 44, 94.9, 'Camera', 'الكاميرا'], ['notes', 54, 94.9, 'Notes', 'الملاحظات'], ['library', 86, 94.9, 'App library', 'مكتبة البرامج']];
  let locked = true, open = null;
  const tell = () => {
    hint.textContent = locked ? say('It works. Swipe up to unlock.', 'ده شغال بجد. اسحب لفوق عشان تفتحه.')
      : open ? say('Press the real home button to go back.', 'دوس زرار الهوم الحقيقي عشان ترجع.')
      : say('Tap YouTube, Store, Settings, Studio, or the Dock.', 'دوس على يوتيوب أو المتجر أو الإعدادات أو ستوديو أو الشريط.');
    spots.inert = locked || !!open;
  };
  const unlock = () => { if (!locked) return; locked = false; lock.style.transform = ''; lock.classList.add('go', 'up'); spots.classList.add('pulse'); tell(); };
  const relock = () => { locked = true; close(); lock.classList.add('go'); lock.classList.remove('up'); tell(); };
  const start = p => {
    app.style.transformOrigin = p[1] + '% ' + p[2] + '%';
    app.src = 'img/screen/' + p[0] + '.webp'; app.alt = p[3] + ' on NOXEN OS';
    app.decode().catch(() => {}).then(() => { open = p[0]; app.classList.add('open'); tell(); });
  };
  function close() { open = null; app.classList.remove('open'); app.alt = ''; }
  for (const p of PLACES) {
    const b = document.createElement('button');
    b.type = 'button'; b.style.left = p[1] + '%'; b.style.top = p[2] + '%'; b.p = p;
    b.addEventListener('click', () => start(p)); spots.append(b);
  }
  app.addEventListener('click', () => { if (open === 'youtube') { app.src = 'img/screen/video.webp'; open = 'video'; } });
  $('#homekey').addEventListener('click', () => { if (locked) unlock(); else if (open) { close(); tell(); } else relock(); });
  let y0 = null, dy = 0;
  lock.addEventListener('pointerdown', e => { y0 = e.clientY; dy = 0; lock.setPointerCapture(e.pointerId); lock.classList.remove('go'); });
  lock.addEventListener('pointermove', e => { if (y0 === null) return; dy = Math.min(0, e.clientY - y0); lock.style.transform = `translateY(${dy}px)`; });
  const drop = () => {
    if (y0 === null) return; y0 = null; lock.classList.add('go');
    if (dy < -lock.clientHeight * .14 || dy > -6) unlock(); else lock.style.transform = '';
  };
  lock.addEventListener('pointerup', drop); lock.addEventListener('pointercancel', drop);

  // the recovery: a job shows its page, in the language of the site
  const recPic = $('#rec .scr'), jobs = $$('.jobs button');
  let rec = 'home', recNow = 'img/rec/home.webp';
  const showRec = () => {
    const u = `img/rec/${rec}${lang === 'ar' ? '-ar' : ''}.webp`;
    if (u === recNow) return;
    recNow = u; const im = new Image(); im.src = u;
    im.decode().catch(() => {}).then(() => {
      if (recNow !== u) return;
      recPic.style.opacity = 0;
      setTimeout(() => { recPic.src = recNow; recPic.style.opacity = ''; }, still ? 0 : 160);
    });
  };
  for (const b of jobs) b.addEventListener('click', () => { rec = b.dataset.rec; jobs.forEach(x => x.setAttribute('aria-pressed', x === b)); showRec(); });

  // a look changes the tablet and the page
  const wa = $('#wa'), wb = $('#wb'); let front = wa;
  const look = (b, first) => {
    const k = b.dataset.look, back = front === wa ? wb : wa, url = `img/wall/${k}.webp`;
    $$('.looks button').forEach(x => x.setAttribute('aria-pressed', x === b));
    html.dataset.look = k; html.style.setProperty('--acc', b.dataset.c); save('noxen-look', k);
    if (first && k === 'crystal') return;
    home.src = `img/look/${k}.webp`;
    const im = new Image(); im.onload = () => { back.style.backgroundImage = `url(${url})`; back.style.opacity = 1; front.style.opacity = 0; front = back; }; im.src = url;
    if (!first) { if (locked) unlock(); if (open) close(); tell(); }
  };
  $$('.looks button').forEach(b => b.addEventListener('click', () => look(b)));
  const kept = $(`.looks button[data-look="${load('noxen-look') || 'crystal'}"]`); if (kept) look(kept, true);

  // what works and what is left: one group on a wide screen, filtered
  const groups = $$('.grp'), side = $$('.side button'), seg = $$('.seg button'), none = $('.none');
  let g = 0, f = 'all';
  const list = () => {
    let n = 0;
    for (const x of groups) {
      const rows = $$('li', x); let seen = 0;
      for (const r of rows) { r.hidden = f !== 'all' && !r.classList.contains(f); if (!r.hidden) seen++; }
      x.hidden = !seen || (f === 'all' && +x.dataset.g !== g); if (!x.hidden) n++;
    }
    none.hidden = n > 0;
    side.forEach(b => b.setAttribute('aria-pressed', f === 'all' && +b.dataset.g === g));
    seg.forEach(b => b.setAttribute('aria-pressed', b.dataset.f === f));
  };
  side.forEach(b => b.addEventListener('click', () => { g = +b.dataset.g; f = 'all'; list(); }));
  seg.forEach(b => b.addEventListener('click', () => { f = b.dataset.f; list(); }));
  list();

  // the Dock shows where you are
  const dock = $$('.dock a[href^="#"]'), at = dock.map(a => document.getElementById(a.getAttribute('href').slice(1))), bar = $('.bar');
  let due = false;
  const where = () => {
    due = false; bar.classList.toggle('on', scrollY > 30);
    let n = 0; at.forEach((s, i) => { if (s.getBoundingClientRect().top < innerHeight * .4) n = i; });
    dock.forEach((a, i) => i === n ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current'));
  };
  addEventListener('scroll', () => { if (!due) { due = true; requestAnimationFrame(where); } }, { passive: true });

  const words = () => {
    html.lang = lang; html.dir = lang === 'ar' ? 'rtl' : 'ltr';
    for (const [n, en] of nodes) n.innerHTML = lang === 'ar' ? n.dataset.ar : en;
    $('#lang').textContent = lang === 'ar' ? 'English' : 'العربية';
    showRec();
    for (const b of spots.children) b.setAttribute('aria-label', say('Open ' + b.p[3], 'افتح ' + b.p[4]));
    for (const a of $$('.dock a')) a.setAttribute('aria-label', $('span', a).textContent);
    clock(); tell();
  };
  $('#lang').addEventListener('click', () => { lang = lang === 'ar' ? 'en' : 'ar'; save('noxen-lang', lang); words(); });
  words(); where(); setInterval(clock, 10000);
})();
