// 공휴일 데이터를 만들어 src-tauri/data/holidays.json 에 저장한다. (앱은 실행 중 인터넷을 쓰지 않는다)
// 사용: cd tools && npm i && node gen-holidays.mjs
import Holidays from 'date-holidays';
import { writeFileSync, mkdirSync } from 'node:fs';

const FIRST = 2025, LAST = 2032;
const pad = (n) => String(n).padStart(2, '0');
const key = (d) => `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
const parse = (s) => new Date(`${s}T00:00:00Z`);
const add = (s, n) => { const d = parse(s); d.setUTCDate(d.getUTCDate() + n); return key(d); };
const dow = (s) => parse(s).getUTCDay(); // 0 = 일

/** 라이브러리의 날짜 범위(date ~ 기간)를 하루씩 펼친다. */
function expand(h) {
  const date = h.date.slice(0, 10);
  const days = Math.max(1, Math.round((new Date(h.end) - new Date(h.start)) / 864e5));
  return Array.from({ length: days }, (_, i) => add(date, i));
}

function generic(code, year) {
  const hd = new Holidays(code);
  const out = new Map();
  for (const h of hd.getHolidays(year)) {
    if (h.type !== 'public') continue;
    for (const d of expand(h)) out.set(d, out.has(d) && !out.get(d).includes(h.name) ? `${out.get(d)} / ${h.name}` : h.name);
  }
  return out;
}

// 한국: 라이브러리는 설날 연휴를 하루 늦게 잡고 대체공휴일/임시공휴일/선거일도 빠져 있어서 직접 보정한다.
const KR_TEMP = { // 임시공휴일·선거일 (이후 지정되는 것은 앱에서 직접 추가)
  '2025-01-27': '임시공휴일',
  '2025-06-03': '제21대 대통령선거',
  '2026-06-03': '제9회 전국동시지방선거',
};
function korea(year) {
  const hd = new Holidays('KR');
  const base = new Map(); // date -> name
  const groups = []; // 설날/추석 연휴 묶음
  for (const h of hd.getHolidays(year)) {
    if (h.type !== 'public' || h.name.includes('대체')) continue;
    const date = h.date.slice(0, 10);
    if (h.name === '설날') { const g = [add(date, -1), date, add(date, 1)]; groups.push({ name: h.name, days: g }); g.forEach((d) => base.set(d, h.name)); }
    else if (h.name === '추석') { const g = [date, add(date, 1), add(date, 2)]; groups.push({ name: h.name, days: g }); g.forEach((d) => base.set(d, h.name)); }
    else base.set(date, base.has(date) ? `${base.get(date)} / ${h.name}` : h.name);
  }
  const out = new Map(base);
  const isOff = (d) => out.has(d) || dow(d) === 0 || dow(d) === 6;
  const nextFree = (d) => { let x = add(d, 1); while (isOff(x)) x = add(x, 1); return x; };
  const noSub = new Set(['신정', '현충일', '제헌절']);

  // 설날/추석: 연휴가 일요일 또는 다른 공휴일과 겹치면 하루 대체
  for (const g of groups) {
    const overlap = g.days.some((d) => dow(d) === 0 || (base.get(d) && base.get(d) !== g.name));
    if (overlap) { const d = nextFree(g.days[2]); out.set(d, `${g.name} (대체공휴일)`); }
  }
  // 그 외: 토·일 또는 다른 공휴일과 겹치면 대체 (어린이날은 겹침 포함, 신정·현충일·제헌절 제외)
  const names = new Map();
  for (const [d, n] of base) if (n !== '설날' && n !== '추석') names.set(d, n);
  const sorted = [...names.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  for (const [d, n] of sorted) {
    const parts = n.split(' / ');
    const eligible = parts.filter((p) => !noSub.has(p));
    if (!eligible.length) continue;
    // 주말이거나 같은 날 다른 공휴일과 겹치면 대체공휴일을 하루만 둔다.
    if (dow(d) === 0 || dow(d) === 6 || parts.length > 1) out.set(nextFree(d), `${eligible[0]} (대체공휴일)`);
  }
  for (const [d, n] of Object.entries(KR_TEMP)) if (d.startsWith(String(year))) out.set(d, n);
  return out;
}

const countries = Object.keys(new Holidays().getCountries()).sort();
const data = {};
for (const code of countries) {
  const rows = new Map();
  for (let y = FIRST; y <= LAST; y++) {
    let m;
    try { m = code === 'KR' ? korea(y) : generic(code, y); } catch { continue; }
    for (const [d, n] of m) rows.set(d, n);
  }
  if (rows.size) data[code] = [...rows.entries()].sort((a, b) => a[0].localeCompare(b[0]));
}

mkdirSync('../src-tauri/data', { recursive: true });
writeFileSync('../src-tauri/data/holidays.json', JSON.stringify({ first: FIRST, last: LAST, countries: data }));
console.log('countries:', Object.keys(data).length);
for (const y of [2025, 2026, 2027]) console.log(y, data.KR.filter(([d]) => d.startsWith(y)).map(([d, n]) => `${d.slice(5)} ${n}`).join(', '));
