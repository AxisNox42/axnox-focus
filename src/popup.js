const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const win = window.__TAURI__.window.getCurrentWindow();
const $ = (id) => document.getElementById(id);
const pad = (n) => String(n).padStart(2, '0');
const e = (s) => String(s).replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));

let closeTimer = null, tick = null;

function nameLine(names) {
  return names.length > 1 ? `${names[0]} 외 ${names.length - 1}개` : names[0] || '';
}

function set(t, h, k1, v1, k2, v2) {
  $('topT').textContent = t; $('title').innerHTML = h;
  $('k1').textContent = k1; $('v1').textContent = v1; $('k2').textContent = k2; $('v2').textContent = v2;
  $('kv').hidden = !k1;
}

function buttons(list) {
  $('btns').innerHTML = list.map(([id, label, cls]) => `<button class="btn ${cls || ''}" id="${id}">${label}</button>`).join('');
}

function render(p) {
  if (!p) return;
  clearTimeout(closeTimer); clearInterval(tick);
  $('pop').className = 'pop ' + p.kind;

  if (p.kind === 'grace') {
    // 남은 시간은 마감 시각에서 계산하므로 5분·1분 전 알림이 와도 계속 맞는다.
    const mins = () => Math.max(1, Math.ceil((p.deadline_ms - Date.now()) / 60000));
    set('곧 종료돼요', '', '종료까지', '', '풀리는 시간', p.ends_at);
    const upd = () => {
      const s = Math.max(0, Math.round((p.deadline_ms - Date.now()) / 1000));
      $('v1').textContent = `${pad(Math.floor(s / 60))}:${pad(s % 60)}`;
      $('title').innerHTML = `차단 시간이 시작됐어요<small>${e(nameLine(p.names))} 이(가) ${mins()}분 안에 종료돼요. 지금 저장하세요.</small>`;
    };
    upd(); tick = setInterval(upd, 1000);
    buttons([['ok', '확인', 'primary']]);
    $('ok').onclick = () => win.close();
  } else if (p.kind === 'quit') {
    set('종료', '정말 종료할까요?<small>종료하면 차단이 멈춰요.</small>', '', '', '', '');
    buttons([['cancel', '취소'], ['go', '종료', 'danger']]);
    $('cancel').onclick = () => win.close();
    const go = $('go');
    const doQuit = async () => {
      try { await invoke('quit_app'); } catch (err) { $('title').innerHTML = `정말 종료할까요?<small>${e(err)}</small>`; }
    };
    go.onclick = doQuit;
    let left = p.wait_secs;
    if (left > 0) {
      $('title').innerHTML = `차단 중이에요<small>${left}초 기다려야 종료할 수 있어요.</small>`;
      go.disabled = true;
      const upd = () => {
        left -= 1;
        if (left > 0) { go.textContent = `종료 (${left})`; $('title').innerHTML = `차단 중이에요<small>${left}초 기다려야 종료할 수 있어요.</small>`; }
        else { clearInterval(tick); go.disabled = false; go.textContent = '종료'; $('title').innerHTML = '정말 종료할까요?<small>종료하면 차단이 멈춰요.</small>'; }
      };
      go.textContent = `종료 (${left})`;
      tick = setInterval(upd, 1000);
    }
  } else if (p.kind === 'newgames') {
    set('새 게임', `새 게임이 설치됐어요<small>${e(nameLine(p.names))}${p.count > 1 ? ` (${p.count}개)` : ''}</small>`, '', '', '', '');
    buttons([['later', '나중에'], ['addg', '차단 목록에 추가', 'primary']]);
    $('later').onclick = async () => { await invoke('dismiss_pending_games'); win.close(); };
    $('addg').onclick = async () => { await invoke('add_pending_games'); win.close(); };
  } else {
    set('차단됨', `${e(nameLine(p.names))}<small>차단 시간이라 종료했어요.</small>`,
      '풀리는 시간', p.ends_at, '오늘 막은 횟수', `${p.today_count}회`);
    buttons([['ok', '확인', 'primary']]);
    $('ok').onclick = () => win.close();
    // 자동 닫힘 바를 처음부터 다시 돌린다.
    const bar = $('bar'); bar.style.animation = 'none'; void bar.offsetWidth; bar.style.animation = '';
    closeTimer = setTimeout(() => win.close(), 6000);
  }
}

// HUD 크기 설정: 창 크기는 백엔드가 맞추고, 안쪽 내용은 같은 비율로 키운다.
invoke('get_settings').then((st) => { document.documentElement.style.zoom = st.hud_scale / 100; });

listen('popup:update', async (ev) => {
  const st = await invoke('get_settings');
  document.documentElement.style.zoom = st.hud_scale / 100;
  render(ev.payload);
});
invoke('get_popup_payload').then(render);
