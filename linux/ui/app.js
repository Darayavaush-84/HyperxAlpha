'use strict';

const $ = id => document.getElementById(id);
const buttons = ['voice', 'sidetone'];
const timerChoices = [...document.querySelectorAll('input[name=minutes]')];
const themes = [...document.querySelectorAll('input[name=theme]')];
const scheme = matchMedia('(prefers-color-scheme: light)');
const connection = {
  searching: ['Ricerca in corso', 'Attendo una risposta dal ricevitore USB.'],
  no_dongle: ['Ricevitore assente', 'Inserisci il dongle USB per usare i controlli wireless.'],
  disconnected: ['Cuffie scollegate', 'Il ricevitore è pronto. Accendi le cuffie per collegarle.'],
  connected: ['Collegate', 'Lettura della batteria in corso.'],
  denied: ['Accesso negato', 'Controlla i permessi del ricevitore. Dopo aver installato la regola USB, ricollega il dongle.'],
  busy: ['Ricevitore occupato', 'Chiudi l’altra applicazione che gestisce le cuffie. Riproverò a breve.'],
  multiple: ['Più ricevitori', 'Lascia collegato un solo ricevitore Cloud Alpha Wireless.'],
  unsupported: ['Interfaccia sconosciuta', 'Questo ricevitore usa un formato diverso da quello supportato.'],
  timeout: ['Nessuna risposta', 'Controlla il ricevitore. Riproverò a breve.'],
  io_error: ['Collegamento interrotto', 'Controlla la porta USB. Riproverò a breve.']
};
let model = null;
let pending = null;
let dragging = false;
let noticeTimer;
let responseTimer;

function inform(message) {
  clearTimeout(noticeTimer);
  $('notice').textContent = message;
  $('notice').hidden = !message;
  if (message) noticeTimer = setTimeout(() => { $('notice').hidden = true; }, 6500);
}

function setTheme(theme) {
  const resolved = theme === 'system' ? (scheme.matches ? 'light' : 'dark') : theme;
  document.documentElement.dataset.theme = resolved;
  for (const radio of themes) radio.checked = radio.value === theme;
}

function readTheme() {
  let theme;
  try { theme = localStorage.getItem('theme'); } catch { /* No persistent storage. */ }
  setTheme(themes.some(item => item.value === theme) ? theme : 'system');
}
readTheme();
scheme.addEventListener('change', readTheme);
for (const radio of themes) radio.addEventListener('change', () => {
  setTheme(radio.value);
  try { localStorage.setItem('theme', radio.value); } catch { inform('Tema applicato solo a questa finestra.'); }
});

function showLevel(n) {
  $('number').textContent = n == null ? 'N.d.' : String(n).replace('-', '−');
}

function battery(s) {
  const h = s.headset;
  const connected = s.status === 'connected';
  const [label, hint] = connection[s.status] || connection.io_error;
  $('link').textContent = label;
  $('link').dataset.state = connected ? 'active' : (s.status === 'searching' ? '' : 'warning');
  const present = connected && h.battery != null;
  $('energy').hidden = !present;
  $('hint').hidden = present;
  $('hint').textContent = connected && !present ? 'Livello di batteria non disponibile.' : hint;
  if (!present) return;
  $('energy').dataset.low = String(h.battery <= 20);
  $('energy').dataset.charging = String(h.charging === true);
  $('fill').setAttribute('width', String(23 * h.battery / 100));
  $('progress').value = h.battery;
  $('percent').textContent = h.battery + '%';
  $('power').toggleAttribute('hidden', h.charging !== true);
  $('charge').textContent = h.charging == null ? 'Carica da verificare' : h.charging ? 'In carica' : s.cable ? 'Cavo collegato' : 'A batteria';
}

function render() {
  if (!model) return;
  const { state: s, mode, version } = model;
  const h = s.headset;
  const demo = mode === 'demo';
  const readonly = mode === 'read_only';
  const active = s.status === 'connected';
  const editable = active && !readonly && !pending;
  $('mode').hidden = mode === 'live';
  $('mode').textContent = demo ? 'Demo' : readonly ? 'Sola lettura' : '';
  $('tray').hidden = demo;
  $('refresh').disabled = !!pending;
  $('mode-info').textContent = demo
    ? 'Prova i comandi su dati simulati. La demo non accede alle cuffie.'
    : readonly ? 'Puoi osservare lo stato delle cuffie. I controlli sono in sola lettura.'
    : 'I profili e gli effetti scelti si riattivano quando colleghi le cuffie. Il volume e il mute non vengono memorizzati dall’app.';
  for (const el of document.querySelectorAll('.version')) el.textContent = 'HyperX Alpha ' + version;
  battery(s);
  const linuxMute = model.mixer?.input?.muted;
  $('microphone').textContent = !active ? 'Non disponibile' : h.boom === false ? 'Asta rimossa'
    : h.muted === true ? 'Silenziato' : linuxMute ? 'Mute in Linux' : h.boom && h.muted === false ? 'Attivo' : 'Non disponibile';
  $('microphone').dataset.state = !active ? '' : h.boom === false || h.muted || linuxMute ? 'warning' :
    h.boom && h.muted === false ? 'active' : '';
  $('mic-toggle').disabled = !editable || !h.boom || h.muted == null;
  $('mic-toggle').textContent = h.muted ? (linuxMute ? 'Riattiva cuffia' : 'Riattiva') : linuxMute ? 'Riattiva Linux' : 'Silenzia';
  $('mic-toggle').title = !h.muted && linuxMute ? 'Riattiva in Linux' : 'Controlla il mute della cuffia';
  $('system-mute').setAttribute('aria-checked', String(linuxMute === true));
  $('system-mute').classList.toggle('unknown', linuxMute == null);
  $('system-mute').disabled = !editable || !h.boom || h.muted == null || linuxMute == null || (linuxMute && h.muted);
  for (const key of ['input','output']) {
    const ep = model.mixer?.[key];
    const slider = $(key);
    slider.disabled = !editable || !ep || (key === 'input' && (!h.boom || h.muted !== false || ep.muted));
    if (!slider.dataset.moving || slider.disabled) {
      delete slider.dataset.moving;
      slider.value = Math.min(100,ep?.percent ?? 0);
      $(key+'-percent').textContent = ep ? (ep.muted ? 'Mute · ' : '') + ep.percent + '%' : 'N.d.';
    }
  }
  for (const key of buttons) {
    $(key).disabled = !editable || h[key] == null;
    $(key).setAttribute('aria-checked', String(h[key] === true));
    $(key).classList.toggle('unknown', h[key] == null);
  }
  $('level').disabled = !editable || !h.sidetone || h.level == null || !h.boom || h.muted !== false;
  if (!dragging || $('level').disabled) {
    dragging = false;
    $('level').value = h.level ?? -4;
    showLevel(h.level);
  }
  $('timer').disabled = !editable || h.timer == null;
  for (const radio of timerChoices) radio.checked = h.timer === Number(radio.value);
  $('receiver').textContent = demo ? 'Simulato' : ['no_dongle', 'multiple', 'searching'].includes(s.status) ?
    'Non identificato' : '03f0:098d';
  $('firmware').textContent = s.receiver_firmware ?? 'Non disponibile';
  $('cable').textContent = s.cable?.product ?? 'Non rilevata';
  $('revision').textContent = s.cable?.revision ?? 'Non disponibile';
  $('boom').textContent = h.boom == null ? 'Non rilevata' : h.boom ? 'Inserita' : 'Rimossa';
  $('mute').textContent = h.muted == null ? 'Non rilevato' : h.muted ? 'Attivo' : 'Disattivato';
  $('cable-note').textContent = demo ? 'I dati mostrati sono simulati.' : s.cable ?
    'La revisione proviene dalla cuffia collegata via USB-C. L’audio passa dal ricevitore wireless.' :
    'Collega la cuffia con un cavo USB-C dati per leggerne la revisione.';
  const time = s.last_sync ? new Date(s.last_sync * 1000).toLocaleTimeString('it-IT') : '';
  $('sync').textContent = pending === 'refresh' ? 'Aggiornamento…' : pending ? 'Verifica modifica…' :
    demo ? 'Simulazione offline' : time ? 'Lettura delle ' + time : 'In attesa di dati';
  window.renderStudio?.();
}

function accept(update) {
  if (model && update.revision < model.revision) return;
  if (pending && update.completed > model.completed) {
    pending = null;
    clearTimeout(responseTimer);
  }
  if (update.error && update.revision !== model?.revision) inform(update.error);
  model = update;
  render();
}

async function request(command, args) {
  if (pending || !model) return;
  pending = command;
  inform('');
  render();
  responseTimer = setTimeout(() => {
    pending = null;
    render();
    inform('Risposta in ritardo. Controlla lo stato prima di riprovare.');
  }, 9000);
  try {
    await window.__TAURI__.core.invoke(command, args);
  } catch (error) {
    clearTimeout(responseTimer);
    pending = null;
    render();
    inform(String(error));
  }
}

function change(control, value) {
  if (model?.mode === 'read_only' || model?.state.status !== 'connected') return;
  request('configure', { setting: { control, value }, generation: model.state.generation });
}

function mix(control, value) {
  if (!model || model.mode === 'read_only' || model.state.status !== 'connected') return;
  const serial = model.mixer?.[control === 'output' ? 'output' : 'input']?.serial;
  if (serial) request('mixer', {setting:{control,value},serial,generation:model.state.generation});
}
for (const key of ['input', 'output']) {
  const slider = $(key);
  let target;
  const identify = () => JSON.stringify([model?.state.generation,model?.mixer?.[key]?.serial,model?.mixer?.[key]?.percent]);
  slider.addEventListener('pointerdown', () => { target = identify(); });
  slider.addEventListener('input', () => {
    target ??= identify();
    slider.dataset.moving = '1';
    $(key+'-percent').textContent = slider.value+'%';
  });
  slider.addEventListener('change', () => {
    delete slider.dataset.moving;
    const stale = target && target !== identify();
    target = null;
    if (stale) {
      render();
      inform('Il dispositivo o il volume è cambiato. Controlla prima di riprovare.');
      return;
    }
    mix(key, Number(slider.value));
  });
  slider.addEventListener('pointercancel', () => { target = null; delete slider.dataset.moving; render(); });
}
// The button can change meaning between pressing and releasing. A physical
// mute event must never turn a click on "Silenzia" into an unmute command.
function microphoneAction(id, apply) {
  const button = $(id);
  let start;
  const signature = () => JSON.stringify([model?.state.generation,model?.state.status,
    model?.state.headset.boom,model?.state.headset.muted,model?.mixer?.input?.muted,model?.mixer?.input?.serial]);
  button.addEventListener('pointerdown', () => {start = signature();});
  button.addEventListener('pointercancel', () => {start = null;});
  button.addEventListener('keydown', e => {
    if (e.key === ' ' || e.key === 'Enter') {
      if (e.repeat) e.preventDefault();
      else start = signature();
    }
  });
  button.addEventListener('click', () => {
    const changed = start && start !== signature();
    start = null;
    if (changed) {
      inform('Lo stato del microfono è cambiato. Controlla prima di riprovare.');
      return;
    }
    if (!button.disabled) apply();
  });
}
microphoneAction('mic-toggle', () => {
  const muted = model.state.headset.muted;
  if (!muted && model.mixer?.input?.muted) mix('system_mute', false);
  else change('mic_mute', !muted);
});
microphoneAction('system-mute', () => mix('system_mute', !model.mixer.input.muted));

for (const key of buttons) $(key).addEventListener('click', () => change(key, !model.state.headset[key]));
for (const radio of timerChoices) radio.addEventListener('change', () => change('timer', Number(radio.value)));
$('level').addEventListener('input', () => {
  dragging = true;
  showLevel($('level').value);
});
$('level').addEventListener('change', () => {
  dragging = false;
  change('level', Number($('level').value));
});
$('level').addEventListener('pointercancel', () => { dragging = false; render(); });
$('refresh').addEventListener('click', () => request('refresh'));
$('settings').addEventListener('click', () => $('preferences').showModal());
$('about').addEventListener('click', () => $('details').showModal());
$('tray').addEventListener('click', async () => {
  try { await window.__TAURI__.core.invoke('minimize_to_tray'); }
  catch (error) { inform(String(error)); }
});

async function start() {
  const api = window.__TAURI__;
  if (!api) {
    $('link').textContent = 'Applicazione non avviata';
    $('hint').textContent = 'Apri HyperX Alpha dal programma eseguibile o usa la modalità demo.';
    $('refresh').disabled = true;
    return;
  }
  try {
    await api.event.listen('alpha-state', e => accept(e.payload));
    accept(await api.core.invoke('snapshot'));
  } catch (error) {
    $('link').textContent = 'Lettore non disponibile';
    $('hint').textContent = 'Chiudi e riapri il pannello.';
    inform(String(error));
  }
}
start();
