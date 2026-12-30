'use strict';

(async () => {
  if (!await i18n.ready) return;
  const api = window.__TAURI__;
  const bands = [32,64,125,250,500,1000,2000,4000,8000,16000];
  const alerts = ['early','low','critical','full'];
  const modes = [...document.querySelectorAll('input[name=spatial]')];
  let view, presets = [], busy = false, profileMode, confirmAction, draft;
  let previousNames, closingTimer, pendingSlider, sendingSlider, roomDraft;
  const ambience = $('ambience');
  const writable = () => model && model.mode !== 'read_only' && view && !busy;
  const db = i18n.db;
  for (const id of ['overview','audio']) {
    $(id+'-tab').addEventListener('click', () => {
      for (const key of ['overview','audio']) {
        $(key).hidden = id !== key;
        $(key+'-tab').setAttribute('aria-pressed',String(key === id));
      }
      window.scrollTo(0,0);
    });
  }

  const sliders = bands.map((hz,i) => {
    const label = document.createElement('label');
    const value = document.createElement('output');
    const fader = document.createElement('input');
    const caption = document.createElement('span');
    Object.assign(fader,{type:'range',min:'-10',max:'10',step:'0.1',value:'0',id:'band-'+i,disabled:true});
    fader.setAttribute('aria-label',hz + ' Hz');
    fader.setAttribute('aria-orientation','vertical');
    value.setAttribute('for',fader.id);
    caption.textContent = hz < 1000 ? hz : hz/1000 + 'k';
    label.append(value, fader, caption);
    $('sliders').append(label);
    const display = n => {
      value.textContent = n === 0 ? '0' : db(n);
      value.dataset.changed = String(n !== 0);
      fader.setAttribute('aria-valuetext',db(n)+' dB');
    };
    display(0);
    fader.addEventListener('input', () => {
      draft = sliders.map(s => Number(s.fader.value));
      display(draft[i]);
    });
    function commit() {
      if (!draft) return;
      const gains_db = draft;
      draft = null;
      sendSlider({action:'gains',gains_db});
    }
    fader.addEventListener('change',commit);
    fader.addEventListener('pointercancel',()=>{draft=null;renderStudio();});
    fader.addEventListener('dblclick', () => {
      fader.value = 0;
      fader.dispatchEvent(new Event('input'));
      commit();
    });
    return {fader,display};
  });

  function showAmount(amount) {
    $('ambience-percent').textContent = i18n.percent(amount);
    ambience.setAttribute('aria-valuetext',i18n.percent(amount));
  }
  ambience.addEventListener('input',()=>{
    roomDraft = Number(ambience.value);
    showAmount(roomDraft);
  });
  ambience.addEventListener('change',()=>{
    const amount = Number(ambience.value);
    roomDraft = null;
    sendSlider({action:'ambience',amount});
  });
  ambience.addEventListener('pointercancel',()=>{roomDraft=null;renderStudio();});

  function profiles(a) {
    const names = JSON.stringify([i18n.code(),presets.map(p=>p.name),a.custom.map(p=>p.name),!!a.profile]);
    if (previousNames !== names) {
      previousNames = names;
      const list = $('profile');
      list.replaceChildren();
      if (!a.profile) {
        const option = new Option(t('edited'),'');
        option.disabled = true;
        list.add(option);
      }
      for (const [label,items] of [[t('presets'),presets],[t('custom'),a.custom]]) {
        if (!items.length) continue;
        const group = document.createElement('optgroup');
        group.label = label;
        for (const p of items) {
          const key = 'preset_' + p.name.toLowerCase().replaceAll(' ', '_');
          group.append(new Option(items === presets ? t(key) : p.name, p.name));
        }
        list.append(group);
      }
    }
    $('profile').value = a.profile;
    $('manage-profile').hidden = !a.custom.some(p=>p.name===a.profile);
  }

  function renderStudio() {
    if (!view || !model) return;
    const a = view.audio;
    const connection = model.state.status === 'connected';
    const editable = writable();
    const h = view.remaining_hours;
    $('remaining').hidden = h == null || !connection || !!model.state.cable || model.state.headset.charging !== false;
    $('remaining').textContent = h == null ? '' : h < 1 ? t('hours_short') : t('hours_left', {hours:h});
    for (const name of alerts) $(name).checked = view.alerts[name];
    for (const id of ['language','profile','eq-on','flat','save-profile','manage-profile','spatial','alerts','reset-history','retry']) $(id).disabled = !editable;
    $('language').value = view.language;
    $('eq-on').setAttribute('aria-checked',String(a.enabled));
    profiles(a);
    for (const [i,{fader,display}] of sliders.entries()) {
      fader.disabled = !editable && sendingSlider !== 'gains';
      if (!draft && sendingSlider !== 'gains') {
        fader.value = a.gains_db[i];
        display(a.gains_db[i]);
      }
    }
    $('headroom').textContent = a.enabled
      ? t('eq_compensation', {db:db(view.plan.preamp_db)})
      : t('eq_off');
    for (const radio of modes) radio.checked = radio.value === a.spatial;
    const engine = view.engine;
    const source = engine.source_channels;
    const input = source === 2 ? t('source_stereo') : source === 1 ? t('source_mono')
      : source ? t('source_multi',{count:source}) : 'HyperX';
    const stereo = a.spatial === 'stereo';
    $('room').hidden = stereo;
    ambience.disabled = stereo || (!editable && sendingSlider !== 'ambience');
    if (roomDraft == null && sendingSlider !== 'ambience') {
      ambience.value = a.ambience;
      showAmount(a.ambience);
    }
    const rear = a.spatial === '5.1';
    $('spatial-info').textContent = stereo ? t('stereo_hint')
      : source === 2 ? (a.ambience ? t(rear ? 'rear_stereo' : 'side_stereo') : t('room_off_hint'))
      : source === 1 ? t('mono_hint')
      : source > 2 ? t('multichannel_hint')
      : a.ambience ? t(rear ? 'rear_front' : 'side_front') : t('source_only');
    const effect = stereo
      ? (view.plan.gains_db.some(v => v !== 0) ? t('stereo_eq') : t('stereo_dry'))
      : source === 2 && !a.ambience ? t('room_off') : t('virtual',{mode:a.spatial});
    $('graph').textContent = model.mode === 'demo' ? t('preview') : model.mode === 'read_only' ? t('saved_readonly')
      : !connection ? t('waiting_headset') : engine.error ? t(engine.error) : (engine.active
        ? input + ' · ' + effect : t('direct'));
    $('graph').dataset.state = engine.error ? 'warning' : engine.active ? 'active' : '';
    $('retry').hidden = !engine.error;
    $('history-info').textContent = view.warning ? t(view.warning)
      : view.missed_battery != null ? t('notify_failed',{level:view.missed_battery}) : t('history_hint');
  }
  window.renderStudio = renderStudio;

  function acceptStudio(data) {
    if (view && data.revision < view.revision) return;
    const changed = i18n.apply(data.language);
    if (changed) {
      cancelReset();
      inform('');
    }
    if (data.warning && data.warning !== view?.warning) inform(t(data.warning));
    if (data.missed_battery != null && data.missed_battery !== view?.missed_battery) {
      inform(t('notify_failed',{level:data.missed_battery}));
    }
    if (data.engine.error && data.engine.error !== view?.engine.error) inform(t(data.engine.error));
    view = data;
    if (changed) render();
    else renderStudio();
  }

  async function edit(kind,value) {
    if (!writable()) return false;
    busy = true;
    for (const id of ['language','profile','eq-on','flat','save-profile','manage-profile','spatial','alerts','reset-history','retry','profile-confirm','delete-profile']) $(id).disabled = true;
    if (sendingSlider !== 'gains') for (const {fader} of sliders) fader.disabled = true;
    if (sendingSlider !== 'ambience') ambience.disabled = true;
    try {
      acceptStudio(await api.core.invoke('studio_change',{edit:value === undefined ? {kind} : {kind,value}}));
      return true;
    } catch (e) {
      if ($('profile-dialog').open) $('profile-error').textContent = t(String(e));
      else inform(t(String(e)));
      return false;
    } finally {
      busy = false;
      $('profile-confirm').disabled = $('delete-profile').disabled = false;
      renderStudio();
    }
  }
  const audio = value => edit('audio',value);
  // Keep the active slider usable while waiting for PipeWire. Only the
  // latest amount or complete EQ curve needs to follow an in-flight edit.
  async function sendSlider(change) {
    if (sendingSlider) {
      if (sendingSlider === change.action) pendingSlider = change;
      return;
    }
    sendingSlider = change.action;
    try {
      while (change) {
        pendingSlider = null;
        if (!await audio(change)) break;
        change = pendingSlider;
      }
    } finally {
      pendingSlider = sendingSlider = null;
      renderStudio();
    }
  }
  $('language').addEventListener('change',e=>edit('language',e.target.value));
  $('eq-on').addEventListener('click',()=>audio({action:'enable',enabled:!view.audio.enabled}));
  $('profile').addEventListener('change',e=>audio({action:'select',name:e.target.value}));
  $('flat').addEventListener('click',()=>audio({action:'select',name:t('preset_flat')}));
  $('retry').addEventListener('click',()=>edit('retry'));
  for (const radio of modes) radio.addEventListener('change',()=>audio({action:'spatial',spatial:radio.value}));
  for (const key of alerts) $(key).addEventListener('change',()=>edit('alerts',{...view.alerts,[key]:$(key).checked}));
  const reset = $('reset-history');
  const cancelReset = () => { clearTimeout(closingTimer); reset.textContent = t('reset_history'); closingTimer = null; };
  reset.addEventListener('click',async ()=>{
    if (closingTimer) {
      cancelReset();
      if (await edit('reset_history')) $('history-info').textContent = t('history_cleared');
    } else {
      reset.textContent = t('confirm_reset');
      closingTimer = setTimeout(cancelReset,4500);
    }
  });
  $('preferences').addEventListener('close',cancelReset);

  const dialog = $('profile-dialog');
  const nameInput = $('profile-name');
  function clearConfirmation(){
    confirmAction = '';
    $('profile-error').textContent = '';
    $('profile-confirm').textContent = profileMode === 'save' ? t('save') : t('rename');
    $('delete-profile').textContent = t('delete');
  }
  function showDialog(mode) {
    if (!writable()) return;
    profileMode = mode;
    const save = mode === 'save';
    $('profile-title').textContent = save ? t('save_profile') : t('manage_profile');
    nameInput.value = save ? '' : view.audio.profile;
    $('delete-profile').hidden = save;
    clearConfirmation();
    dialog.showModal();
    nameInput.focus();
    nameInput.select();
  }
  $('save-profile').addEventListener('click',()=>showDialog('save'));
  $('manage-profile').addEventListener('click',()=>showDialog('rename'));
  $('profile-close').addEventListener('click',()=>dialog.close());
  nameInput.addEventListener('input',clearConfirmation);
  $('profile-form').addEventListener('submit',async e=>{
    e.preventDefault();
    const name = nameInput.value.trim();
    const exists = view.audio.custom.some(p=>p.name===name);
    if (profileMode === 'save' && exists && confirmAction !== 'overwrite') {
      confirmAction = 'overwrite';
      $('profile-error').textContent = t('err_duplicate');
      $('profile-confirm').textContent = t('overwrite');
      return;
    }
    const change = profileMode === 'save' ? {action:'save',name,overwrite:exists}
      : {action:'rename',name:view.audio.profile,new_name:name};
    if(await audio(change)) dialog.close();
  });
  $('delete-profile').addEventListener('click',async ()=>{
    if (confirmAction !== 'delete') {
      confirmAction = 'delete';
      $('delete-profile').textContent = t('confirm_delete');
      $('profile-error').textContent = t('keep_curve');
    } else if (await audio({action:'delete',name:view.audio.profile})) dialog.close();
  });
  try {
    await api.event.listen('alpha-studio',e=>acceptStudio(e.payload));
    const [initial,items] = await api.core.invoke('studio_snapshot');
    presets = items;
    acceptStudio(initial);
    renderStudio();
  } catch {
    $('graph').textContent = t('err_audio');
  }
})();
