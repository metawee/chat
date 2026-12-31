// The update window. The program looks, checks and installs; this page only shows how far it got.
const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
const $ = (id) => document.getElementById(id);
const POLL_MS = 400;
let answer = '';

const SHOWN = {
  checking: () => ({ title: 'بندوّر على تحديث…', later: 'إغلاق' }),
  current: () => ({ title: 'عندك آخر إصدار', later: 'تمام' }),
  available: ({ version }) => ({
    title: `فيه إصدار جديد: ${version}`, detail: 'البرنامج هيقفل ويفتح لوحده، وإعداداتك هتفضل زي ما هي.',
    go: 'حدّث', answer: 'install', later: 'بعدين',
  }),
  downloading: ({ version }) => ({ title: `بينزّل الإصدار ${version}…`, detail: 'البرنامج هيقفل ويفتح لوحده.' }),
  failed: ({ problem }) => ({ title: 'التحديث ماكملش', detail: problem, go: 'صفحة التنزيل', answer: 'page', later: 'إغلاق' }),
};

function show(state) {
  const shown = SHOWN[state.stage](state);
  if ($('title').textContent !== shown.title) $('title').textContent = shown.title;
  $('detail').textContent = shown.detail ?? '';
  answer = shown.answer ?? '';
  $('go').hidden = !shown.go;
  $('go').textContent = shown.go ?? '';
  $('later').hidden = !shown.later;
  $('later').textContent = shown.later ?? '';
}

async function refresh() {
  try {
    show(await invoke('update_state'));
  } finally {
    setTimeout(refresh, POLL_MS);
  }
}

$('go').addEventListener('click', () => { if (answer) invoke('update_answer', { answer }); });
$('later').addEventListener('click', () => invoke('update_answer', { answer: 'later' }));
refresh();
