/* 24시간 시계로 시간 범위를 고르는 컨트롤. 0시가 맨 위, 시계 방향. 오전은 주황, 오후는 파랑. */
(function () {
  const NS = 'http://www.w3.org/2000/svg';
  const C = 130, R = 84, W = 16, STEP = 5;
  const DAY = 1440, HALF = 720;
  const pad = (n) => String(n).padStart(2, '0');
  const isAm = (m) => ((m % DAY) + DAY) % DAY < HALF;
  const cls = (m) => (isAm(m) ? 'am' : 'pm');
  const mod = (m) => ((m % DAY) + DAY) % DAY;

  const pt = (m, r = R) => {
    const a = (mod(m) / DAY) * 2 * Math.PI;
    return [C + r * Math.sin(a), C - r * Math.cos(a)];
  };
  // m1 → m2 (시계 방향, 길이 ≤ 12시간) 호
  const arc = (m1, m2) => {
    const [x1, y1] = pt(m1), [x2, y2] = pt(m2);
    return `M${x1.toFixed(2)} ${y1.toFixed(2)}A${R} ${R} 0 0 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  };
  const el = (name, attrs = {}, parent) => {
    const e = document.createElementNS(NS, name);
    for (const k in attrs) e.setAttribute(k, attrs[k]);
    if (parent) parent.appendChild(e);
    return e;
  };
  const label12 = (m) => {
    const x = mod(m), h = Math.floor(x / 60), mi = x % 60;
    const h12 = h % 12 === 0 ? 12 : h % 12;
    return `${h < 12 ? '오전' : '오후'} ${h12}:${pad(mi)}`;
  };
  const dur = (s, e) => { const d = mod(e - s); return d === 0 ? DAY : d; };

  window.createDial = function (host, { start, end, onChange }) {
    let s = start, e = end;
    host.classList.add('dial');
    host.innerHTML = '';
    const svg = el('svg', { viewBox: `0 0 ${C * 2} ${C * 2}`, class: 'dial-svg' }, host);

    // 오전/오후 배경 반원
    el('path', { d: arc(0, HALF), class: 'trk am', 'stroke-width': W, fill: 'none' }, svg);
    el('path', { d: arc(HALF, DAY - 0.001), class: 'trk pm', 'stroke-width': W, fill: 'none' }, svg);

    // 눈금과 숫자
    for (let h = 0; h < 24; h++) {
      const major = h % 6 === 0;
      const [x1, y1] = pt(h * 60, R + W / 2 + 4), [x2, y2] = pt(h * 60, R + W / 2 + (major ? 11 : 7));
      el('line', { x1, y1, x2, y2, class: major ? 'tick major' : 'tick' }, svg);
    }
    [[0, '0'], [360, '6'], [720, '12'], [1080, '18']].forEach(([m, t]) => {
      const [x, y] = pt(m, R + W / 2 + 24);
      const tx = el('text', { x, y: y + 4, class: 'tnum', 'text-anchor': 'middle' }, svg);
      tx.textContent = t;
    });

    const pieces = el('g', {}, svg);
    const body = el('path', { class: 'hit', fill: 'none', 'stroke-width': W + 10 }, svg); // 범위 통째로 끌기
    const hs = el('circle', { r: 11, class: 'hnd start', tabindex: 0, role: 'slider', 'aria-label': '시작 시간' }, svg);
    const he = el('circle', { r: 11, class: 'hnd end', tabindex: 0, role: 'slider', 'aria-label': '끝 시간' }, svg);

    const c1 = el('text', { x: C, y: C - 22, class: 'ctr sm', 'text-anchor': 'middle' }, svg);
    const c2 = el('text', { x: C, y: C - 2, class: 'ctr arrow', 'text-anchor': 'middle' }, svg);
    const c3 = el('text', { x: C, y: C + 22, class: 'ctr sm2', 'text-anchor': 'middle' }, svg);

    function draw() {
      pieces.innerHTML = '';
      let pos = s, remain = dur(s, e);
      // 정오/자정 경계에서 잘라 오전은 주황, 오후는 파랑으로 칠한다.
      while (remain > 0) {
        const into = mod(pos) % HALF;
        const take = Math.min(remain, HALF - into);
        el('path', { d: arc(pos, pos + take), class: `seg ${cls(pos)}`, 'stroke-width': W, fill: 'none' }, pieces);
        pos += take; remain -= take;
      }
      // 클릭 영역: 12시간을 넘을 수 있으므로 둘로 나눠 그린다
      const d = dur(s, e);
      body.setAttribute('d', d <= HALF ? arc(s, s + d) : arc(s, s + HALF) + arc(s + HALF, s + d));
      const [sx, sy] = pt(s), [ex, ey] = pt(e);
      hs.setAttribute('cx', sx); hs.setAttribute('cy', sy); hs.setAttribute('class', `hnd start ${cls(s)}`);
      he.setAttribute('cx', ex); he.setAttribute('cy', ey); he.setAttribute('class', `hnd end ${cls(e)}`);
      hs.setAttribute('aria-valuetext', label12(s)); he.setAttribute('aria-valuetext', label12(e));
      c1.textContent = label12(s); c1.setAttribute('class', `ctr sm ${cls(s)}`);
      c2.textContent = '↓'; c2.setAttribute('class', 'ctr arrow');
      c3.textContent = label12(e); c3.setAttribute('class', `ctr sm ${cls(e)}`);
      const m = dur(s, e);
      host.dataset.summary = `${Math.floor(m / 60)}시간${m % 60 ? ` ${m % 60}분` : ''}`;
      sum.textContent = host.dataset.summary + (mod(s + m) < mod(s) || (mod(s) + m) >= DAY ? ' · 다음날 종료' : '');
    }

    const sum = document.createElement('div');
    sum.className = 'dial-sum';
    const legend = document.createElement('div');
    legend.className = 'dial-legend';
    legend.innerHTML = '<span class="am">● 오전</span><span class="pm">● 오후</span>';
    host.append(sum, legend);

    const minuteAt = (ev) => {
      const r = svg.getBoundingClientRect();
      const x = ((ev.clientX - r.left) / r.width) * C * 2 - C;
      const y = ((ev.clientY - r.top) / r.height) * C * 2 - C;
      let a = Math.atan2(x, -y); if (a < 0) a += 2 * Math.PI;
      return mod(Math.round(((a / (2 * Math.PI)) * DAY) / STEP) * STEP);
    };

    let mode = null, grab = 0, s0 = 0, e0 = 0;
    const emit = () => { draw(); onChange && onChange(s, e); };
    const down = (m) => (ev) => {
      ev.preventDefault();
      svg.setPointerCapture(ev.pointerId);
      mode = m; grab = minuteAt(ev); s0 = s; e0 = e;
    };
    hs.addEventListener('pointerdown', down('s'));
    he.addEventListener('pointerdown', down('e'));
    body.addEventListener('pointerdown', down('m'));
    // 빈 트랙을 누르면 가까운 손잡이를 그 자리로
    svg.addEventListener('pointerdown', (ev) => {
      if (ev.target !== svg && !ev.target.classList.contains('trk')) return;
      const m = minuteAt(ev);
      const near = (a) => Math.min(mod(a - m), mod(m - a));
      mode = near(s) <= near(e) ? 's' : 'e';
      svg.setPointerCapture(ev.pointerId);
      move(ev);
    });
    function move(ev) {
      if (!mode) return;
      const m = minuteAt(ev);
      if (mode === 's' && m !== e) s = m;
      else if (mode === 'e' && m !== s) e = m;
      else if (mode === 'm') { const d = m - grab; s = mod(s0 + d); e = mod(e0 + d); }
      emit();
    }
    svg.addEventListener('pointermove', move);
    const up = () => { mode = null; };
    svg.addEventListener('pointerup', up);
    svg.addEventListener('pointercancel', up);

    const key = (isStart) => (ev) => {
      const step = ev.key === 'PageUp' || ev.key === 'PageDown' ? 60 : STEP;
      const dir = ['ArrowRight', 'ArrowUp', 'PageUp'].includes(ev.key) ? 1 : ['ArrowLeft', 'ArrowDown', 'PageDown'].includes(ev.key) ? -1 : 0;
      if (!dir) return;
      ev.preventDefault();
      const n = mod((isStart ? s : e) + dir * step);
      if (isStart ? n !== e : n !== s) { isStart ? (s = n) : (e = n); emit(); }
    };
    hs.addEventListener('keydown', key(true));
    he.addEventListener('keydown', key(false));

    draw();
    return {
      set(ns, ne) { if (ns !== ne) { s = ns; e = ne; draw(); } },
      get: () => [s, e],
    };
  };
})();
