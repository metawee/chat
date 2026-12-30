// The settings page. The program checks and saves everything; this page only shows it.
const invoke = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
const $ = (id) => document.getElementById(id);
const REACH_MS = 6000;
let acceptedUnreachable = '';

function say(text, warning = false) {
  $('message').hidden = !text;
  $('message').textContent = text;
  $('message').classList.toggle('warn', warning);
}

function schemeName() {
  return $('scheme').value.trim().split(':')[0].toLowerCase();
}

function showLink() {
  $('link').textContent = `${schemeName() || 'cwswhatsapp'}://launch?session={session}`;
}

function siteAddress() {
  const typed = $('url').value.trim();
  if (typed.includes('://')) return typed;
  return `${/^(localhost|127\.0\.0\.1)(:|\/|$)/i.test(typed) ? 'http' : 'https'}://${typed}`;
}

// Any answer at all means the address is right; the browser hides what the answer says.
async function reachable(address) {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), REACH_MS);
  try {
    await fetch(address, { mode: 'no-cors', cache: 'no-store', credentials: 'omit', signal: stop.signal });
    return true;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

async function save(event) {
  event.preventDefault();
  say('');
  $('save').disabled = true;
  try {
    const address = siteAddress();
    const wellFormed = /^https?:\/\/[^\s/]+/i.test(address);
    if (wellFormed && acceptedUnreachable !== address && !(await reachable(address))) {
      acceptedUnreachable = address;
      say('الموقع ده مابيردش دلوقتي. راجع الرابط والنت، أو دوس حفظ تاني علشان تحفظه زي ما هو.', true);
      return;
    }
    await invoke('save_settings', { url: $('url').value, scheme: $('scheme').value });
  } catch (error) {
    say(typeof error === 'string' ? error : 'حصل خطأ ومتحفظش حاجة. جرّب تاني.');
  } finally {
    $('save').disabled = false;
  }
}

async function copyLink() {
  try {
    await navigator.clipboard.writeText($('link').textContent);
    $('copy').textContent = 'اتنسخ';
  } catch {
    getSelection().selectAllChildren($('link'));
    $('copy').textContent = 'انسخه بإيدك';
  }
  setTimeout(() => { $('copy').textContent = 'نسخ'; }, 1800);
}

async function start() {
  const saved = await invoke('load_settings');
  $('url').value = saved.url;
  $('scheme').value = saved.scheme;
  $('version').textContent = `v${saved.version}`;
  if (saved.first) $('intro').textContent = 'أول تشغيل: راجع الرابطين ودوس حفظ. هيتحفظوا على الجهاز ده.';
  showLink();
}

$('scheme').addEventListener('input', showLink);
$('copy').addEventListener('click', copyLink);
$('form').addEventListener('submit', save);
start().catch(() => say('مقدرناش نقرا الإعدادات. اقفل البرنامج وافتحه تاني.'));
