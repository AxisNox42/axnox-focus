const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWin = window.__TAURI__.window.getCurrentWindow();

const $ = (id) => document.getElementById(id);
// macOS: apps are .app bundles, starts at login, no Task Manager
const IS_MAC = /Mac/.test(navigator.platform || navigator.userAgent);
const T = (win, mac) => (IS_MAC ? mac : win);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const DAYS = ['월', '화', '수', '목', '금', '토', '일'];
const pad = (n) => String(n).padStart(2, '0');
const hhmm = (ms) => { const d = new Date(ms); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
const mm2t = (m) => `${pad(Math.floor(m / 60))}:${pad(m % 60)}`;
const t2mm = (t) => { const [h, m] = t.split(':').map(Number); return h * 60 + m; };
const fmtDur = (ms) => { const s = Math.max(0, Math.floor(ms / 1000)); return `${pad(Math.floor(s / 3600))}:${pad(Math.floor(s % 3600 / 60))}:${pad(s % 60)}`; };

function dayLabel(ms) {
  const d = new Date(ms), n = new Date();
  const diff = Math.round((new Date(d.getFullYear(), d.getMonth(), d.getDate()) - new Date(n.getFullYear(), n.getMonth(), n.getDate())) / 864e5);
  if (diff === 0) return '오늘';
  if (diff === 1) return '내일';
  return `${DAYS[(d.getDay() + 6) % 7]}요일`;
}

/* ---------- 창 ---------- */
$('btn-close').onclick = () => appWin.close();
$('btn-min').onclick = () => appWin.minimize();

const tabs = document.querySelectorAll('.nav .tab[data-tab]');
tabs.forEach((b) => b.addEventListener('click', () => {
  tabs.forEach((x) => x.classList.toggle('active', x === b));
  document.querySelectorAll('.page').forEach((p) => p.classList.toggle('active', p.id === 'p-' + b.dataset.tab));
  refresh();
}));

/* ---------- 모달 ---------- */
function openModal(html, wide = false) { $('sheet').className = wide ? 'sheet wide' : 'sheet'; $('sheet').innerHTML = html; $('modal').classList.add('open'); }
function closeModal() { $('modal').classList.remove('open'); $('sheet').innerHTML = ''; }
const applyFont = (pct) => { document.documentElement.style.zoom = pct / 100; };
const ap = (m) => (m < 720 ? 'am' : 'pm');
$('modal').addEventListener('mousedown', (e) => { if (e.target === $('modal')) closeModal(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeModal(); });

/* ---------- 오늘 ---------- */
let S = null;
let skew = 0;           // 서버 시계와의 차이
const nowMs = () => Date.now() + skew;

function renderToday() {
  if (!S) return;
  const n = nowMs();
  const win = $('win');
  win.classList.toggle('blocking', S.blocking);
  $('navStatus').textContent = S.blocking ? '감시 중' : '대기 중';
  $('pillT').textContent = S.blocking ? '차단 중' : '차단 대기';
  $('holPill').hidden = !S.holiday_today;
  if (S.holiday_today) $('holPill').textContent = `공휴일 · ${S.holiday_today} (주말로 처리)`;

  let off = 352;
  if (S.blocking) {
    const rem = S.ends_ms - n, total = S.ends_ms - S.started_ms;
    $('ringT').textContent = fmtDur(rem);
    $('ringS').textContent = '남은 시간';
    $('heroH').textContent = '집중 중이에요';
    $('heroP').textContent = `${hhmm(S.ends_ms)} 까지 차단 목록이 실행되지 않아요.`;
    off = 352 * (1 - Math.max(0, Math.min(1, rem / total)));
    if (rem <= 0) refresh();
  } else if (S.next_start_ms) {
    const until = S.next_start_ms - n;
    $('ringT').textContent = fmtDur(until);
    $('ringS').textContent = '다음 차단까지';
    $('heroH').textContent = '지금은 자유 시간';
    $('heroP').textContent = `다음 차단은 ${dayLabel(S.next_start_ms)} ${hhmm(S.next_start_ms)} 에 시작돼요.`;
    off = 352 * (1 - Math.min(1, until / 864e5));
    if (until <= 0) refresh();
  } else {
    $('ringT').textContent = '—';
    $('ringS').textContent = '예정 없음';
    $('heroH').textContent = '지금은 자유 시간';
    $('heroP').textContent = S.has_schedules ? '예정된 차단이 없어요.' : '시간표에서 차단 시간을 추가해 주세요.';
  }
  $('ringFg').style.strokeDashoffset = off;
}

function renderTodayStatic() {
  $('sCount').textContent = S.today_count;
  $('sCountS').textContent = `어제 ${S.yesterday_count}회`;
  const m = S.blocked_minutes_today;
  $('sMin').textContent = m >= 60 ? `${Math.floor(m / 60)}h ${pad(m % 60)}m` : `${m}m`;
  if (S.blocking) {
    $('sNextL').textContent = '풀리는 시간';
    $('sNext').textContent = hhmm(S.ends_ms);
    $('sNextS').textContent = S.next_start_ms ? `다음 차단 ${dayLabel(S.next_start_ms)} ${hhmm(S.next_start_ms)}` : '';
  } else {
    $('sNextL').textContent = '다음 차단';
    $('sNext').textContent = S.next_start_ms ? hhmm(S.next_start_ms) : '—';
    $('sNextS').textContent = S.next_start_ms ? dayLabel(S.next_start_ms) : '';
  }
  $('recent').innerHTML = S.recent.length
    ? S.recent.map((r) => `<div class="row"><span>${esc(r.name)}</span><span>${hhmm(r.ts_ms)}</span></div>`).join('')
    : '<div class="none">아직 막은 기록이 없어요.</div>';
}

function renderLog() {
  const max = Math.max(1, ...S.week);
  const today = (new Date().getDay() + 6) % 7;
  $('bars').innerHTML = S.week.map((c, i) =>
    `<div class="bar${i === today ? ' today' : ''}"><b>${c}</b><i style="height:${Math.round(c / max * 100)}%"></i><span>${DAYS[i]}</span></div>`).join('');
  const top = Math.max(1, ...S.top_week.map((t) => t[1]));
  $('rank').innerHTML = S.top_week.length
    ? S.top_week.map(([n, c]) => `<div class="r"><span class="n">${esc(n)}</span><div class="t"><i style="width:${Math.round(c / top * 100)}%"></i></div><span>${c}</span></div>`).join('')
    : '<div class="empty">아직 기록이 없어요.</div>';
}

/* ---------- 차단 목록 ---------- */
if (IS_MAC) { const b = $('btn-pick'); if (b) b.textContent = '+ 앱 추가'; }

async function renderBlock() {
  const items = await invoke('get_blocklist');
  $('blist').innerHTML = items.length ? items.map((b) => `
    <div class="card lift item">
      <div class="ico">${b.icon ? `<img src="${esc(b.icon)}" alt="">` : esc(b.name.charAt(0) || '?')}</div>
      <div class="meta"><div class="name">${esc(b.name)}</div><div class="path${b.exists ? '' : ' missing'}" title="${esc(b.path)}">${esc(b.path)}${b.exists ? '' : ' (파일 없음)'}</div></div>
      <span class="count">${b.count}회</span><span class="hash">${esc(b.hash_short)}</span>
      <button class="rm" data-rm="${esc(b.id)}" title="삭제">✕</button>
    </div>`).join('') : '<div class="empty">차단할 프로그램을 추가해 주세요.</div>';
}
$('blist').addEventListener('click', async (e) => {
  const id = e.target.dataset.rm;
  if (!id) return;
  await invoke('remove_exe', { id });
  renderBlock();
});
$('btn-pick').onclick = async () => {
  try { if (await invoke('pick_exe')) renderBlock(); } catch (err) { alert(err); }
};
$('btn-running').onclick = async () => {
  openModal(`<h3>실행 중인 프로그램</h3><input class="search" id="psearch" placeholder="검색" autofocus><div class="plist" id="plist"><div class="empty">불러오는 중…</div></div>
    <div class="foot"><span class="err" id="perr"></span><button class="btn" id="pclose">닫기</button></div>`);
  $('pclose').onclick = closeModal;
  const list = await invoke('list_running');
  const draw = (q = '') => {
    const f = list.filter((p) => (p.name + p.path).toLowerCase().includes(q.toLowerCase()));
    $('plist').innerHTML = f.length ? f.map((p) => `<button data-path="${esc(p.path)}">${esc(p.name)}<small>${esc(p.path)}</small></button>`).join('') : '<div class="empty">없어요.</div>';
  };
  draw();
  $('psearch').oninput = (e) => draw(e.target.value);
  $('plist').onclick = async (e) => {
    const b = e.target.closest('button[data-path]');
    if (!b) return;
    try { await invoke('add_exe', { path: b.dataset.path }); closeModal(); renderBlock(); }
    catch (err) { $('perr').textContent = err; }
  };
};

$('btn-steam').onclick = async () => {
  openModal(`<h3>게임 찾기</h3><div class="plist tall" id="steamlist"><div class="empty">설치된 게임을 찾는 중…</div></div>
    <div class="foot"><span class="err" id="serr"></span><div class="r"><button class="btn" id="sclose">닫기</button><button class="btn primary" id="sadd2" disabled>추가</button></div></div>`);
  $('sclose').onclick = closeModal;
  let items;
  try { items = await invoke('scan_games'); } catch (err) { $('steamlist').innerHTML = `<div class="empty">${esc(err)}</div>`; return; }
  if (!items.length) { $('steamlist').innerHTML = '<div class="empty">설치된 게임을 찾지 못했어요.<br>목록에 없는 건 “' + T('exe 추가', '앱 추가') + '”로 직접 넣어 주세요.</div>'; return; }

  const groups = [];
  items.forEach((it, i) => {
    let g = groups.find((x) => x.name === it.group);
    if (!g) groups.push(g = { name: it.group, rows: [] });
    g.rows.push([it, i]);
  });
  $('steamlist').innerHTML = groups.map((g, gi) => `
    <div class="ghead"><span>${esc(g.name)}</span><button class="btn ghost sm" data-g="${gi}">전체 선택</button></div>
    ${g.rows.map(([it, i]) => `
    <label class="chk${it.already ? ' done' : ''}"><input type="checkbox" data-i="${i}" data-g="${gi}" ${it.already ? 'disabled' : it.launcher ? '' : 'checked'}>
      ${it.icon ? `<img class="gi" src="${esc(it.icon)}" alt="">` : '<span class="gi"></span>'}
      <span>${esc(it.name)}${it.already ? ' · 추가됨' : it.launcher ? ' · 런처 (선택하면 런처 자체도 차단)' : ''}<small>${esc(it.path)}</small></span></label>`).join('')}`).join('');

  const sync = () => {
    const n = document.querySelectorAll('#steamlist input:checked').length;
    $('sadd2').disabled = !n; $('sadd2').textContent = n ? `${n}개 추가` : '추가';
  };
  $('steamlist').onchange = sync; sync();
  $('steamlist').onclick = (e) => {
    const gi = e.target.dataset.g;
    if (gi === undefined || e.target.tagName !== 'BUTTON') return;
    const boxes = [...document.querySelectorAll(`#steamlist input[data-g="${gi}"]:not(:disabled)`)];
    const all = boxes.every((b) => b.checked);
    boxes.forEach((b) => { b.checked = !all; });
    sync();
  };
  $('sadd2').onclick = async () => {
    const picks = [...document.querySelectorAll('#steamlist input:checked')].map((c) => items[+c.dataset.i]);
    try { await invoke('add_games', { items: picks }); closeModal(); renderBlock(); }
    catch (err) { $('serr').textContent = err; }
  };
};

/* ---------- 시간표 ---------- */
let schedules = [];

function schedCard(s) {
  const over = s.end <= s.start;
  return `<div class="card lift sc${s.enabled ? '' : ' off'}">
    <div class="sc-top"><div><div class="time"><span class="${ap(s.start)}">${mm2t(s.start)}</span><em>→</em><span class="${ap(s.end)}">${mm2t(s.end)}</span>${over ? '<sup>+1일</sup>' : ''}</div><div class="name">${esc(s.name || '이름 없음')}</div></div>
      <div class="toggle${s.enabled ? ' on' : ''}" data-toggle="${esc(s.id)}"></div></div>
    <div class="days">${DAYS.map((d, i) => `<span class="${s.days.includes(i) ? 'on' : ''}">${d}</span>`).join('')}</div>
    <div class="sc-foot"><span>${durLabel(s)}${over ? ' · 다음날 종료' : ''}${s.enabled ? '' : ' · 꺼짐'}</span><button class="btn ghost sm" data-edit="${esc(s.id)}">수정</button></div>
  </div>`;
}

async function renderSched() {
  schedules = await invoke('get_schedules');
  const names = [...new Set(schedules.filter((s) => s.group).map((s) => s.group))];
  const loose = schedules.filter((s) => !s.group);
  const gHtml = names.map((g) => {
    const m = schedules.filter((s) => s.group === g);
    const on = m.every((s) => s.enabled), some = m.some((s) => s.enabled);
    const total = m.filter((s) => s.enabled).reduce((a, s) => a + (s.end - s.start + 1440) % 1440, 0);
    const info = some ? `${m.length}개 · 켜진 것 ${Math.floor(total / 60)}시간${total % 60 ? ` ${total % 60}분` : ''}` : `${m.length}개 · 꺼짐`;
    return `<section class="group">
      <div class="ghead2">
        <div class="gname"><b>${esc(g)}</b><span>${info}</span></div>
        <div class="gact"><button class="btn ghost sm" data-gadd="${esc(g)}">+ 시간대</button><button class="btn ghost sm" data-grename="${esc(g)}">이름 변경</button><button class="btn ghost sm" data-gungroup="${esc(g)}">묶음 풀기</button>
          <div class="toggle${on ? ' on' : some ? ' half' : ''}" data-gtoggle="${esc(g)}" data-on="${on ? 1 : 0}"></div></div>
      </div>
      <div class="sched">${m.map(schedCard).join('')}</div></section>`;
  }).join('');
  $('slist').innerHTML = gHtml
    + (names.length && loose.length ? '<div class="ghead2 loose"><div class="gname"><b>묶음 없음</b></div></div>' : '')
    + `<div class="sched">${loose.map(schedCard).join('')}<div class="card lift sc add" id="sadd"><b>+</b>시간대 추가</div></div>`;
  $('sgroupnew').style.display = schedules.length ? '' : 'none';
}

function durLabel(s) {
  const m = (s.end - s.start + 1440) % 1440;
  return m % 60 ? `${Math.floor(m / 60)}시간 ${m % 60}분` : `${m / 60}시간`;
}

$('slist').addEventListener('click', async (e) => {
  const t = (sel) => e.target.closest(sel);
  let b;
  if ((b = t('[data-gtoggle]'))) {
    await invoke('set_group_enabled', { group: b.dataset.gtoggle, enabled: b.dataset.on !== '1' });
    await renderSched(); return refresh();
  }
  if ((b = t('[data-toggle]'))) {
    const s = schedules.find((x) => x.id === b.dataset.toggle);
    await invoke('save_schedule', { schedule: { ...s, enabled: !s.enabled } });
    await renderSched(); return refresh();
  }
  if ((b = t('[data-edit]'))) return editSchedule(schedules.find((x) => x.id === b.dataset.edit));
  if ((b = t('[data-gadd]'))) return editSchedule(null, b.dataset.gadd);
  if ((b = t('[data-gungroup]'))) {
    await invoke('rename_group', { old: b.dataset.gungroup, new: '' });
    return renderSched();
  }
  if ((b = t('[data-grename]'))) return renameGroup(b.dataset.grename);
  if (t('#sadd')) editSchedule(null);
});

$('sgroupnew').onclick = () => newGroup();

// 묶음에 들어가지 않은 시간대를 골라 새 묶음으로 만든다.
function newGroup() {
  const loose = schedules.filter((s) => !s.group);
  openModal(`<h3>새 묶음</h3>
    <div class="field"><span class="label">묶음 이름</span><input type="text" id="gname" maxlength="20" placeholder="예: 평일 루틴"></div>
    <div class="field"><span class="label">묶을 시간대</span>
      <div class="plist">${loose.length ? loose.map((s) => `<label class="chk"><input type="checkbox" data-id="${esc(s.id)}"><span>${mm2t(s.start)} → ${mm2t(s.end)} · ${esc(s.name || '이름 없음')}<small>${s.days.map((d) => DAYS[d]).join(' ')}</small></span></label>`).join('') : '<div class="empty">묶음에 들어가지 않은 시간대가 없어요.</div>'}</div></div>
    <div class="err" id="gerr"></div>
    <div class="foot"><span></span><div class="r"><button class="btn" id="gcancel">취소</button><button class="btn primary" id="gsave">만들기</button></div></div>`);
  $('gcancel').onclick = closeModal;
  $('gsave').onclick = async () => {
    const name = $('gname').value.trim();
    const ids = [...document.querySelectorAll('#sheet input[data-id]:checked')].map((c) => c.dataset.id);
    if (!name) { $('gerr').textContent = '이름을 입력해 주세요.'; return; }
    if (!ids.length) { $('gerr').textContent = '묶을 시간대를 하나 이상 골라 주세요.'; return; }
    for (const id of ids) await invoke('save_schedule', { schedule: { ...schedules.find((s) => s.id === id), group: name } });
    closeModal(); renderSched(); refresh();
  };
}

function renameGroup(old) {
  openModal(`<h3>묶음 이름 변경</h3>
    <div class="field"><input type="text" id="gname" maxlength="20" value="${esc(old)}"></div>
    <div class="foot"><span></span><div class="r"><button class="btn" id="gcancel">취소</button><button class="btn primary" id="gsave">저장</button></div></div>`);
  $('gcancel').onclick = closeModal;
  $('gsave').onclick = async () => {
    await invoke('rename_group', { old, new: $('gname').value });
    closeModal(); renderSched();
  };
}

function editSchedule(s, group = '') {
  const cur = s || { id: '', name: '', days: [0, 1, 2, 3, 4], start: 19 * 60, end: 23 * 60, enabled: true, group };
  const days = new Set(cur.days);
  const groups = [...new Set(schedules.filter((x) => x.group).map((x) => x.group))];
  openModal(`<h3>${s ? '시간표 수정' : '시간표 추가'}</h3>
    <div class="edit-grid">
      <div class="field"><span class="label">시간 · 시계를 끌어서 조절해요</span>
        <div id="fdial"></div>
        <div class="times small"><input type="time" id="fstart" value="${mm2t(cur.start)}"><span>→</span><input type="time" id="fend" value="${mm2t(cur.end)}"></div></div>
      <div class="col-fields">
        <div class="field"><span class="label">이름</span><input type="text" id="fname" maxlength="20" value="${esc(cur.name)}" placeholder="예: 오전 집중"></div>
        <div class="field"><span class="label">요일 (시작 기준)</span><div class="days edit" id="fdays">${DAYS.map((d, i) => `<span data-d="${i}" class="${days.has(i) ? 'on' : ''}">${d}</span>`).join('')}</div></div>
        <div class="field"><span class="label">묶음 (선택)</span><input type="text" id="fgroup" list="glist" maxlength="20" value="${esc(cur.group || '')}" placeholder="비워 두면 묶음 없음"><datalist id="glist">${groups.map((g) => `<option value="${esc(g)}">`).join('')}</datalist></div>
      </div>
    </div>
    <div class="err" id="ferr"></div>
    <div class="foot">${s ? '<button class="btn danger sm" id="fdel">삭제</button>' : '<span></span>'}<div class="r"><button class="btn" id="fcancel">취소</button><button class="btn primary" id="fsave">저장</button></div></div>`, true);
  const dial = createDial($('fdial'), {
    start: cur.start, end: cur.end,
    onChange: (a, b) => { $('fstart').value = mm2t(a); $('fend').value = mm2t(b); },
  });
  const typed = () => {
    const a = t2mm($('fstart').value), b = t2mm($('fend').value);
    if (!Number.isNaN(a) && !Number.isNaN(b) && a !== b) dial.set(a, b);
  };
  $('fstart').onchange = typed; $('fend').onchange = typed;
  $('fdays').onclick = (e) => {
    const d = e.target.dataset.d; if (d === undefined) return;
    days.has(+d) ? days.delete(+d) : days.add(+d);
    e.target.classList.toggle('on');
  };
  $('fcancel').onclick = closeModal;
  if (s) $('fdel').onclick = async () => { await invoke('delete_schedule', { id: s.id }); closeModal(); renderSched(); refresh(); };
  $('fsave').onclick = async () => {
    try {
      await invoke('save_schedule', { schedule: { ...cur, name: $('fname').value.trim(), start: t2mm($('fstart').value), end: t2mm($('fend').value), days: [...days], group: $('fgroup').value } });
      closeModal(); renderSched(); refresh();
    } catch (err) { $('ferr').textContent = err; }
  };
}

/* ---------- 공휴일 ---------- */
const regionName = (() => {
  let dn = null;
  try { dn = new Intl.DisplayNames(['ko'], { type: 'region' }); } catch { /* 지원 안 하면 코드로 표시 */ }
  return (c) => { try { return (dn && dn.of(c)) || c; } catch { return c; } };
})();
const dateLabel = (iso) => {
  const d = new Date(iso + 'T00:00:00');
  return `${d.getMonth() + 1}/${d.getDate()} (${DAYS[(d.getDay() + 6) % 7]})`;
};

async function openHolidays() {
  const c = await invoke('get_calendar');
  const opts = c.countries.map((code) => [code, regionName(code)]).sort((a, b) => a[1].localeCompare(b[1], 'ko'));
  openModal(`<h3>공휴일</h3>
    <div class="setrow"><div>공휴일을 주말로 처리<div class="note">평일이 공휴일이면 평일 시간표는 쉬고, 토·일이 들어 있는 시간표가 적용돼요.</div></div>
      <div class="toggle${c.enabled ? ' on' : ''}" id="hon"></div></div>
    <div class="field"><span class="label">나라</span>
      <select class="sel" id="hcountry">${opts.map(([code, n]) => `<option value="${code}"${code === c.country ? ' selected' : ''}>${esc(n)} (${code})</option>`).join('')}</select></div>
    <div class="field"><span class="label">다가오는 공휴일</span>
      <div class="plist" style="min-height:0;max-height:200px">${c.upcoming.length
        ? c.upcoming.map((r) => `<div class="hrow${r.custom ? ' custom' : ''}"><span><span class="d">${dateLabel(r.date)}</span>${esc(r.name)}</span>${r.custom ? `<button class="x" data-rmhol="${r.date}" title="삭제">✕</button>` : ''}</div>`).join('')
        : '<div class="empty">내장 데이터에 남은 공휴일이 없어요.</div>'}</div></div>
    <div class="field"><span class="label">임시공휴일 직접 추가</span>
      <div class="row2"><input type="date" id="hdate" class="search"><button class="btn" id="hadd">추가</button></div>
      <div class="note">갑자기 지정되는 임시공휴일은 여기에 날짜를 넣어 주세요. 내장 데이터는 ${c.data_last_year}년까지예요.</div></div>
    <div class="err" id="herr"></div>
    <div class="foot"><span></span><div class="r"><button class="btn" id="hclose">닫기</button></div></div>`);
  const save = async () => {
    try { await invoke('set_calendar', { enabled: $('hon').classList.contains('on'), country: $('hcountry').value }); }
    catch (err) { $('herr').textContent = err; return; }
    await openHolidays(); refresh();
  };
  $('hon').onclick = () => { $('hon').classList.toggle('on'); save(); };
  $('hcountry').onchange = save;
  $('hclose').onclick = closeModal;
  $('hadd').onclick = async () => {
    if (!$('hdate').value) { $('herr').textContent = '날짜를 골라 주세요.'; return; }
    try { await invoke('add_custom_holiday', { date: $('hdate').value }); await openHolidays(); refresh(); }
    catch (err) { $('herr').textContent = err; }
  };
  $('sheet').querySelectorAll('[data-rmhol]').forEach((b) => b.onclick = async () => {
    await invoke('remove_custom_holiday', { date: b.dataset.rmhol }); await openHolidays(); refresh();
  });
}
$('btn-hol').onclick = openHolidays;

/* ---------- 설정 ---------- */
const FONT_SCALES = [[90, '작게'], [100, '보통'], [110, '조금 크게'], [125, '크게'], [150, '아주 크게']];
const HUD_SCALES = [[80, '작게'], [100, '보통'], [125, '크게'], [150, '아주 크게'], [175, '가장 크게']];
const scaleOpts = (list, cur) => {
  const l = list.some(([v]) => v === cur) ? list : [...list, [cur, '사용자 지정']].sort((a, b) => a[0] - b[0]);
  return l.map(([v, n]) => `<option value="${v}"${v === cur ? ' selected' : ''}>${n} (${v}%)</option>`).join('');
};

async function openSettings() {
  const s = await invoke('get_settings');
  const auto = await invoke('get_autostart');
  const graces = [0, 5, 10, 20, 30, 45, 60];
  if (!graces.includes(s.grace_minutes)) graces.push(s.grace_minutes);
  openModal(`<h3>설정</h3>
    <div class="setrow"><div>${T('Windows 시작 시 자동 실행', '로그인 시 자동 실행')}<div class="note">${T('컴퓨터를 켜면 트레이에 조용히 켜져서 차단 일정을 지켜요.', '로그인하면 메뉴 막대에 조용히 켜져서 차단 일정을 지켜요.')}</div></div>
      <div class="toggle${auto ? ' on' : ''}" id="sauto"></div></div>
    <div class="setrow"><div>게임 중 차단이 시작될 때<div class="note">이미 켜져 있는 게임은 이 시간 뒤에 종료돼요. 5분 전, 1분 전에 다시 알려요.</div></div>
      <select class="sel" id="sgrace">${graces.sort((a, b) => a - b).map((m) => `<option value="${m}"${m === s.grace_minutes ? ' selected' : ''}>${m === 0 ? '바로 종료' : `${m}분`}</option>`).join('')}</select></div>
    <div class="setrow"><div>새 게임 설치 알림<div class="note">새로 설치된 게임을 찾으면 알려 주고, 차단 목록에 추가할지 물어봐요. (10분마다 확인)</div></div>
      <div class="toggle${s.new_game_alerts ? ' on' : ''}" id="snew"></div></div>
    <div class="setrow"><div>프로세스 보호<div class="note">${T('작업 관리자로 끄거나 일시정지할 수 없고, 강제로 종료돼도 자동으로 다시 실행돼요.', '강제로 종료돼도 자동으로 다시 실행돼요.')} 바꾸면 앱을 다시 실행해야 적용돼요.</div></div>
      <div class="toggle${s.protect_process ? ' on' : ''}" id="sprot"></div></div>
    <div class="setrow"><div>글자·화면 크기<div class="note">메인 창의 글자와 화면 전체 크기를 키우거나 줄여요.</div></div>
      <select class="sel" id="sfont">${scaleOpts(FONT_SCALES, s.font_scale)}</select></div>
    <div class="setrow"><div>알림 창(HUD) 크기<div class="note">차단·유예·종료 확인 창의 크기예요. 다음에 뜰 때부터 적용돼요.</div></div>
      <div class="row2"><button class="btn sm" id="shud">미리보기</button><select class="sel" id="shudsel">${scaleOpts(HUD_SCALES, s.hud_scale)}</select></div></div>
    <div class="setrow" id="guide-help"><div>도움말<div class="note">처음 본 안내를 다시 보거나, 기능별 사용 방법을 그림과 함께 봐요. 어디서든 <kbd>F1</kbd>로도 열려요.</div></div>
      <div class="row2"><button class="btn sm" data-guide="tour">둘러보기</button><button class="btn sm primary" data-guide="help">사용 방법</button></div></div>
    <div class="err" id="serr2"></div>
    <div class="foot"><button class="btn danger sm" id="squit">앱 종료</button><div class="r"><button class="btn" id="sdone">닫기</button></div></div>`);
  const save = async () => {
    try {
      await invoke('set_settings', {
        graceMinutes: +$('sgrace').value,
        newGameAlerts: $('snew').classList.contains('on'),
        protectProcess: $('sprot').classList.contains('on'),
        fontScale: +$('sfont').value,
        hudScale: +$('shudsel').value,
      });
    } catch (err) { $('serr2').textContent = err; }
  };
  $('sgrace').onchange = save;
  $('sfont').onchange = () => { applyFont(+$('sfont').value); save(); };
  $('shudsel').onchange = save;
  $('shud').onclick = async () => { await save(); invoke('preview_hud'); };
  $('snew').onclick = () => { $('snew').classList.toggle('on'); save(); };
  $('sprot').onclick = () => { $('sprot').classList.toggle('on'); save(); };
  $('sauto').onclick = async () => {
    $('serr2').textContent = '';
    try {
      const on = await invoke('set_autostart', { enabled: !$('sauto').classList.contains('on') });
      $('sauto').classList.toggle('on', on);
    } catch (err) { $('serr2').textContent = err; }
  };
  $('sdone').onclick = closeModal;
  $('squit').onclick = () => { closeModal(); invoke('request_quit'); };
}
$('btn-settings').onclick = openSettings;
invoke('get_settings').then((st) => applyFont(st.font_scale));

/* ---------- 갱신 ---------- */
async function refresh() {
  S = await invoke('get_state');
  skew = S.now_ms - Date.now();
  renderToday(); renderTodayStatic(); renderLog();
  const active = document.querySelector('.page.active').id;
  if (active === 'p-block') renderBlock();
  if (active === 'p-sched') renderSched();
}
listen('state-changed', refresh);
setInterval(renderToday, 1000);
setInterval(refresh, 10000);
refresh();
