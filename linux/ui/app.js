'use strict';

const $ = id => document.getElementById(id);
const buttons = ['voice', 'sidetone'];
const timerChoices = [...document.querySelectorAll('input[name=minutes]')];
const themes = [...document.querySelectorAll('input[name=theme]')];
const scheme = matchMedia('(prefers-color-scheme: light)');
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
  try { localStorage.setItem('theme', radio.value); } catch { inform(t('err_theme')); }
});

function showLevel(n) {
  $('number').textContent = n == null ? t('na') : String(n).replace('-', '−');
}

function battery(s) {
  const h = s.headset;
  const connected = s.status === 'connected';
  $('link').textContent = t('status_' + s.status);
  $('link').dataset.state = connected ? 'active' : (s.status === 'searching' ? '' : 'warning');
  const present = connected && h.battery != null;
  $('energy').hidden = !present;
  $('hint').hidden = present;
  $('hint').textContent = connected ? t('battery_unknown') : t('hint_' + s.status);
  if (!present) return;
  $('energy').dataset.low = String(h.battery <= 20);
  $('energy').dataset.charging = String(h.charging === true);
  $('fill').setAttribute('width', String(23 * h.battery / 100));
  $('progress').value = h.battery;
  $('percent').textContent = i18n.percent(h.battery);
  $('power').toggleAttribute('hidden', h.charging !== true);
  $('charge').textContent = h.charging == null ? t('charge_unknown') : h.charging ? t('charging') : s.cable ? t('cable_connected') : t('on_battery');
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
  $('mode').textContent = demo ? t('demo') : readonly ? t('read_only') : '';
  $('tray').hidden = demo;
  $('refresh').disabled = !!pending;
  $('mode-info').textContent = t(demo ? 'mode_demo' : readonly ? 'mode_read_only' : 'mode_live');
  for (const el of document.querySelectorAll('.version')) el.textContent = 'HyperX Alpha ' + version;
  battery(s);
  const linuxMute = model.mixer?.input?.muted;
  $('microphone').textContent = !active ? t('unavailable') : h.boom === false ? t('mic_removed')
    : h.muted === true ? t('mic_muted') : linuxMute ? t('mic_linux_muted') : h.boom && h.muted === false ? t('mic_active') : t('unavailable');
  $('microphone').dataset.state = !active ? '' : h.boom === false || h.muted || linuxMute ? 'warning' :
    h.boom && h.muted === false ? 'active' : '';
  $('mic-toggle').disabled = !editable || !h.boom || h.muted == null;
  $('mic-toggle').textContent = h.muted ? (linuxMute ? t('unmute_headset') : t('unmute')) : linuxMute ? t('unmute_linux') : t('mute');
  $('mic-toggle').title = !h.muted && linuxMute ? t('unmute_linux') : t('mute_tip');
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
      $(key+'-percent').textContent = ep ? (ep.muted ? t('muted_level', {level:i18n.percent(ep.percent)}) : i18n.percent(ep.percent)) : t('na');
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
  $('receiver').textContent = demo ? t('simulated') : ['no_dongle', 'multiple', 'searching'].includes(s.status) ?
    t('unidentified') : '03f0:098d';
  $('firmware').textContent = s.receiver_firmware ?? t('unavailable');
  $('cable').textContent = s.cable?.product ?? t('not_detected');
  $('revision').textContent = s.cable?.revision ?? t('unavailable');
  $('boom').textContent = h.boom == null ? t('not_detected') : h.boom ? t('inserted') : t('removed');
  $('mute').textContent = h.muted == null ? t('na') : h.muted ? t('on') : t('off');
  $('cable-note').textContent = demo ? t('demo_details') : s.cable ?
    t('usb_connected') :
    t('usb_connect');
  const time = s.last_sync ? new Date(s.last_sync * 1000).toLocaleTimeString(i18n.code()) : '';
  const unsynced = active || s.status === 'searching' ? 'waiting_data' : 'status_' + s.status;
  $('sync').textContent = pending === 'refresh' ? t('refreshing') : pending ? t('verifying') :
    demo ? t('simulation') : time ? t('last_read',{time}) : t(unsynced);
  window.renderStudio?.();
}

function accept(update) {
  if (model && update.revision < model.revision) return;
  if (pending && update.completed > model.completed) {
    pending = null;
    clearTimeout(responseTimer);
  }
  if (update.error && update.revision !== model?.revision) inform(t(update.error));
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
    inform(t('err_delayed'));
  }, 9000);
  try {
    await window.__TAURI__.core.invoke(command, args);
  } catch (error) {
    clearTimeout(responseTimer);
    pending = null;
    render();
    inform(t(String(error)));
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
    $(key+'-percent').textContent = i18n.percent(slider.value);
  });
  slider.addEventListener('change', () => {
    delete slider.dataset.moving;
    const stale = target && target !== identify();
    target = null;
    if (stale) {
      render();
      inform(t('err_volume_changed'));
      return;
    }
    mix(key, Number(slider.value));
  });
  slider.addEventListener('pointercancel', () => { target = null; delete slider.dataset.moving; render(); });
}
// The button can change meaning between pressing and releasing. A physical
// mute event must never turn a click on "Mute" into an unmute command.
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
      inform(t('err_mic_changed'));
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
  catch (error) { inform(t(String(error))); }
});

async function start() {
  const api = window.__TAURI__;
  if (!await i18n.ready) return;
  try {
    await api.event.listen('alpha-state', e => accept(e.payload));
    accept(await api.core.invoke('snapshot'));
  } catch (error) {
    $('link').textContent = t('err_reader');
    $('hint').textContent = t('err_reopen');
    inform(t(String(error)));
  }
}
start();
