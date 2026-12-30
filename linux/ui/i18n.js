'use strict';

// Resolve the desktop language once in Rust. Reuse its exact catalog for
// native messages, accessible names, dynamic status and the language picker.
const i18n = (() => {
  let catalogs, system, current, decimals, percentages;
  const picker = document.getElementById('language');
  function text(key, args = {}) {
    const message = catalogs?.[current]?.messages[key] ?? catalogs?.en.messages[key] ?? key;
    return message.replace(/\{([a-z]+)\}/g, (original, name) => args[name] ?? original);
  }
  function apply(choice) {
    picker.value = choice;
    const language = choice === 'system' ? system : choice;
    if (language === current) return false;
    current = language;
    document.documentElement.lang = current;
    decimals = new Intl.NumberFormat(current, {minimumFractionDigits:1, maximumFractionDigits:1});
    percentages = new Intl.NumberFormat(current, {style:'percent'});
    picker.options[0].text = text('system_language', {name:catalogs[system].name});
    for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = text(el.dataset.i18n);
    for (const el of document.querySelectorAll('[data-title]')) el.title = text(el.dataset.title);
    for (const el of document.querySelectorAll('[data-label]')) el.setAttribute('aria-label', text(el.dataset.label));
    for (const el of document.querySelectorAll('[data-percent]')) el.textContent = percentages.format(Number(el.dataset.percent) / 100);
    for (const el of document.querySelectorAll('[data-minutes]')) el.textContent = text('minutes', {n:el.dataset.minutes});
    return true;
  }
  async function load() {
    try {
      const data = await window.__TAURI__.core.invoke('localization');
      catalogs = data.catalogs;
      system = data.system;
      picker.add(new Option('', 'system'));
      for (const [id, catalog] of Object.entries(catalogs).sort((a,b) => a[1].name.localeCompare(b[1].name, 'en'))) {
        const option = new Option(catalog.name, id);
        option.lang = id;
        picker.add(option);
      }
      apply(data.choice);
      document.querySelector('.shell').hidden = false;
      return true;
    } catch {
      const notice = document.getElementById('notice');
      notice.textContent = 'Could not load the interface. Please reopen HyperX Alpha.';
      notice.hidden = false;
      return false;
    }
  }
  return {
    text, apply, ready: load(), code: () => current,
    percent: value => percentages.format(value / 100),
    db: value => (value > 0 ? '+' : '') + decimals.format(value).replace('-', '−')
  };
})();
const t = i18n.text;
