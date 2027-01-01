// Scripted simulation of the OpenDive agent UI. No real control, no API.
(function () {
  const $ = (id) => document.getElementById(id);
  const chat = $('chat'), statusEl = $('agent-status'), stopBtn = $('stop-btn');
  const approval = $('approval'), apBody = $('ap-body'), takeover = $('takeover'), tkBody = $('tk-body');
  const overlay = $('overlay'), cursor = $('cursor'), desktop = $('desktop');
  const winSafari = $('win-safari'), winMail = $('win-mail'), winTerm = $('win-term');
  const urlbar = $('urlbar'), results = $('results'), termBody = $('term-body');
  const input = $('quick-input'), sendBtn = $('send-btn2'), micBtn = $('mic-btn');
  const scBtns = document.querySelectorAll('.sc-btn');

  let running = false, stopped = false, timers = [];
  const sleep = (ms) => new Promise(r => timers.push(setTimeout(r, ms)));
  function later(fn, ms) { timers.push(setTimeout(fn, ms)); }

  function setStatus(txt, cls) { statusEl.textContent = '● ' + txt; statusEl.className = 'panel-status ' + (cls || ''); }
  function msg(cls, text) {
    const d = document.createElement('div');
    d.className = 'msg ' + cls; d.textContent = text;
    chat.appendChild(d); chat.scrollTop = chat.scrollHeight;
    return d;
  }
  function act(text) { msg('act', '⚙ ' + text); }
  function clearHL() { overlay.innerHTML = ''; }
  function showWin(el, on) { el.style.display = on ? 'block' : 'none'; }

  function moveCursor(xPct, yPct) {
    cursor.style.left = xPct + '%'; cursor.style.top = yPct + '%';
  }
  function highlight(selector, label) {
    const el = document.querySelector(selector);
    if (!el) return;
    const dRect = desktop.getBoundingClientRect(), eRect = el.getBoundingClientRect();
    const box = document.createElement('div');
    box.className = 'hl-box';
    box.style.left = (eRect.left - dRect.left - 6) + 'px';
    box.style.top = (eRect.top - dRect.top - 6) + 'px';
    box.style.width = (eRect.width + 12) + 'px';
    box.style.height = (eRect.height + 12) + 'px';
    const lb = document.createElement('div');
    lb.className = 'hl-label'; lb.textContent = label;
    box.appendChild(lb);
    overlay.appendChild(box);
    return box;
  }

  async function typeInto(el, text, speed = 24) {
    el.textContent = '';
    for (const ch of text) { if (stopped) return; el.textContent += ch; await sleep(speed); }
  }

  async function scenarioBrowse() {
    msg('user', 'Find the weather in Berlin and summarize the top result.');
    setStatus('working', 'working'); stopBtn.disabled = false;
    await sleep(600);
    msg('agent', 'On it — I\'ll open the browser and search.');
    act('open application "Safari"');
    showWin(winSafari, true); showWin(winMail, false); showWin(winTerm, false);
    await sleep(700);
    moveCursor(30, 32); await sleep(500);
    act('click address bar (300, 240)');
    await typeInto(urlbar, 'weather berlin', 30); await sleep(300);
    act('press Enter');
    await sleep(500);
    results.innerHTML = '';
    const items = ['Berlin, Germany — 14°C, light rain, windy', 'Berlin Temp & Weather — AccuWeather', 'Berlin Weather Radar — wetter.com'];
    for (const it of items) { const d = document.createElement('div'); d.textContent = it; results.appendChild(d); }
    await sleep(600);
    msg('agent', 'Top result: Berlin is ~14°C with light rain and wind. Want me to check tomorrow?');
    act('observe screen → summarize → finish');
    finish();
  }

  async function scenarioEmail() {
    msg('user', 'Draft an email to team@example.com saying the Q3 report is ready, and send it.');
    setStatus('working', 'working'); stopBtn.disabled = false;
    await sleep(600);
    msg('agent', 'Drafting the email now.');
    act('open application "Mail"');
    showWin(winMail, true); showWin(winSafari, false);
    await sleep(700);
    moveCursor(50, 45); await sleep(400);
    act('click "Send"');
    // approval gate
    apBody.textContent = 'Action: send email to team@example.com — Subject: "Q3 report ready". Consequence: the message leaves your outbox and cannot be unsent.';
    approval.classList.remove('hidden');
    setStatus('waiting for approval', 'waiting');
    const decision = await new Promise(res => {
      $('ap-approve').onclick = () => { approval.classList.add('hidden'); res(true); };
      $('ap-reject').onclick = () => { approval.classList.add('hidden'); res(false); };
    });
    if (stopped) return;
    if (decision) {
      act('send email → approved by user');
      msg('agent', 'Sent. The Q3 report email is on its way to the team.');
      finish();
    } else {
      act('send email → rejected by user');
      msg('agent', 'Okay, I won\'t send it. The draft stays in Mail if you want to review it yourself.');
      finish();
    }
  }

  async function scenarioLogin() {
    msg('user', 'Log into the company portal and download the invoice.');
    setStatus('working', 'working'); stopBtn.disabled = false;
    await sleep(600);
    msg('agent', 'The portal needs your credentials — I\'ll hand control to you for the login.');
    act('request takeover: credential entry');
    tkBody.textContent = 'Please log in to the portal yourself (username, password, MFA). I cannot see or type passwords. Press "I\'m done" when finished, then Resume.';
    takeover.classList.remove('hidden');
    setStatus('user in control', 'takeover');
    // simulate user logging in
    showWin(winSafari, true); showWin(winMail, false);
    urlbar.textContent = 'https://portal.company.internal/login';
    await sleep(800);
    act('agent paused — no capture, no input');
    await new Promise(res => {
      $('tk-done').onclick = () => res();
    });
    if (stopped) return;
    takeover.classList.add('hidden');
    msg('agent', 'I see you\'re logged in. Resuming — navigating to Invoices…');
    act('user finished → resume pending → running');
    await sleep(600);
    act('click "Invoices" → click "Download PDF"');
    msg('agent', 'Done — invoice INV-2041.pdf downloaded to ~/Downloads.');
    finish();
  }

  function finish() {
    running = false; stopBtn.disabled = true;
    clearHL(); setStatus('idle');
    scBtns.forEach(b => b.disabled = false);
    input.disabled = false; sendBtn.disabled = false;
  }

  async function run(sc) {
    if (running) return;
    running = true; stopped = false;
    timers.forEach(clearTimeout); timers = [];
    chat.innerHTML = '<div class="msg sys">Demo mode — scripted scenario.</div>';
    clearHL(); approval.classList.add('hidden'); takeover.classList.add('hidden');
    scBtns.forEach(b => b.disabled = true);
    input.disabled = true; sendBtn.disabled = true;
    try {
      if (sc === 'browse') await scenarioBrowse();
      else if (sc === 'email') await scenarioEmail();
      else if (sc === 'login') await scenarioLogin();
    } catch (e) { /* interrupted */ }
    if (running) finish();
  }

  scBtns.forEach(b => b.addEventListener('click', () => run(b.dataset.sc)));
  stopBtn.addEventListener('click', () => {
    stopped = true; running = false;
    timers.forEach(clearTimeout); timers = [];
    act('task cancelled by user');
    msg('sys', 'Stopped. The agent halted mid-task; partial progress was checkpointed.');
    finish();
  });
  sendBtn.addEventListener('click', () => {
    const v = input.value.trim(); if (!v) return;
    msg('user', v); input.value = '';
    msg('sys', '(Demo is scripted — pick a scenario above to see the agent work.)');
  });
  input.addEventListener('keydown', e => { if (e.key === 'Enter') sendBtn.click(); });
  micBtn.addEventListener('click', () => msg('sys', '(Voice demo unavailable — scripted mode.)'));

  // clock
  const clock = $('desk-clock');
  const tick = () => { clock.textContent = new Date().toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'}); };
  tick(); setInterval(tick, 30000);
})();
