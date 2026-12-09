// Browser-preview stand-in for the Tauri bridge. Does nothing inside the real app (window.__TAURI__ exists there).
// Flags: ?blocking=1 차단 중 화면, ?empty=1 빈 목록, popup.html?kind=blocked|grace|quit|newgames.
(function () {
  if (window.__TAURI__) return;
  const q = new URLSearchParams(location.search);
  const now = Date.now();
  const at = (h, m) => { const d = new Date(); d.setHours(h, m, 0, 0); return d.getTime(); };
  const blocking = q.get('blocking') === '1';
  const empty = q.get('empty') === '1';
  let settings = { grace_minutes: 10, new_game_alerts: true, protect_process: false, font_scale: 100, hud_scale: 100 };
  let schedules = empty ? [] : [
    { id: 's1', name: '오전 집중', days: [0, 1, 2, 3, 4], start: 540, end: 700, enabled: true, group: '평일 루틴' },
    { id: 's2', name: '평일 저녁', days: [0, 1, 2, 3, 4], start: 1140, end: 1380, enabled: true, group: '평일 루틴' },
    { id: 's3', name: '밤샘 방지', days: [5, 6], start: 1410, end: 420, enabled: false, group: '' },
  ];
  let block = empty ? [] : [
    { id: 'b1', name: 'LeagueClient.exe', path: 'C:\\Riot Games\\League of Legends\\LeagueClient.exe', exists: true, count: 12, hash_short: '3fa9c1', icon: null },
    { id: 'b2', name: 'Steam.exe', path: 'C:\\Program Files (x86)\\Steam\\steam.exe', exists: true, count: 5, hash_short: '91be07', icon: null },
    { id: 'b3', name: 'VALORANT.exe', path: 'C:\\Riot Games\\VALORANT\\live\\VALORANT.exe', exists: false, count: 2, hash_short: 'c04d2e', icon: null },
  ];
  const state = () => ({
    now_ms: Date.now(), blocking, holiday_today: null, has_schedules: schedules.length > 0,
    started_ms: blocking ? now - 40 * 60000 : null, ends_ms: blocking ? now + 80 * 60000 : null,
    next_start_ms: empty ? null : blocking ? at(19, 0) + 864e5 : now + (3 * 3600 + 12 * 60) * 1000,
    today_count: 7, yesterday_count: 10, blocked_minutes_today: 160,
    recent: empty ? [] : [{ name: 'LeagueClient.exe', ts_ms: at(10, 42) }, { name: 'Steam.exe', ts_ms: at(10, 15) }, { name: 'VALORANT.exe', ts_ms: at(9, 31) }],
    week: [3, 8, 5, 7, 0, 2, 4], top_week: empty ? [] : [['LeagueClient.exe', 18], ['Steam.exe', 9], ['VALORANT.exe', 4]],
  });
  const popups = {
    blocked: { kind: 'blocked', names: ['LeagueClient.exe'], ends_at: '11:40', today_count: 7 },
    grace: { kind: 'grace', names: ['VALORANT.exe', 'Steam.exe'], deadline_ms: now + 9 * 60000, ends_at: '23:00' },
    quit: { kind: 'quit', wait_secs: 0 },
    newgames: { kind: 'newgames', names: ['Hades II'], count: 1 },
  };
  const handlers = {
    get_state: state,
    get_settings: () => settings,
    set_settings: (a) => { settings = { ...settings, grace_minutes: a.graceMinutes, new_game_alerts: a.newGameAlerts, protect_process: a.protectProcess, font_scale: a.fontScale, hud_scale: a.hudScale }; },
    get_autostart: () => true,
    set_autostart: (a) => a.enabled,
    get_blocklist: () => block,
    remove_exe: (a) => { block = block.filter((b) => b.id !== a.id); },
    pick_exe: () => false,
    list_running: () => [{ name: 'Discord.exe', path: 'C:\\Users\\me\\AppData\\Local\\Discord\\Discord.exe' }, { name: 'chrome.exe', path: 'C:\\Program Files\\Google\\Chrome\\chrome.exe' }],
    add_exe: () => {},
    scan_games: () => [
      { group: 'Steam', name: 'Hades II', path: 'D:\\Steam\\steamapps\\common\\Hades II\\Hades2.exe', already: false, launcher: false, icon: null },
      { group: 'Steam', name: 'Steam', path: 'C:\\Program Files (x86)\\Steam\\steam.exe', already: true, launcher: true, icon: null },
      { group: 'Riot', name: 'Riot Client', path: 'C:\\Riot Games\\Riot Client\\RiotClientServices.exe', already: false, launcher: true, icon: null },
    ],
    add_games: () => {},
    get_schedules: () => schedules,
    save_schedule: (a) => { const s = a.schedule; if (!s.id) s.id = 's' + Date.now(); schedules = schedules.some((x) => x.id === s.id) ? schedules.map((x) => (x.id === s.id ? s : x)) : [...schedules, s]; },
    delete_schedule: (a) => { schedules = schedules.filter((s) => s.id !== a.id); },
    set_group_enabled: (a) => { schedules = schedules.map((s) => (s.group === a.group ? { ...s, enabled: a.enabled } : s)); },
    rename_group: (a) => { schedules = schedules.map((s) => (s.group === a.old ? { ...s, group: a.new } : s)); },
    get_calendar: () => ({ enabled: true, country: 'KR', countries: ['KR', 'JP', 'US'], data_last_year: 2030, upcoming: [{ date: '2026-12-25', name: '기독탄신일', custom: false }, { date: '2027-01-01', name: '신정', custom: false }] }),
    set_calendar: () => {}, add_custom_holiday: () => {}, remove_custom_holiday: () => {},
    preview_hud: () => {}, request_quit: () => {}, quit_app: () => {},
    get_popup_payload: () => popups[q.get('kind') || 'blocked'],
    add_pending_games: () => {}, dismiss_pending_games: () => {},
  };
  const win = { close() {}, minimize() {} };
  window.__TAURI__ = {
    core: { invoke: async (cmd, args = {}) => { const h = handlers[cmd]; if (!h) throw new Error('mock: ' + cmd); return h(args); } },
    event: { listen: async () => () => {} },
    window: { getCurrentWindow: () => win },
  };
})();
