// Check references that cross the HTML, JavaScript and Rust boundaries.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {execFileSync} = require('node:child_process');
const root = path.join(__dirname,'..');
const read = file => fs.readFileSync(path.join(root,file),'utf8');
const catalogs = Object.fromEntries(fs.readdirSync(path.join(root,'locales'))
  .filter(f=>f.endsWith('.json')).map(f=>[f.slice(0,-5),JSON.parse(read('locales/'+f))]));
const keys = Object.keys(catalogs.en.messages).sort();
const names = new Set();
const aliases = new Set(Object.keys(catalogs));
const fields = s => (s.match(/\{[a-z]+\}/g) || []).sort();
const desktop = execFileSync(process.execPath,[path.join(root,'packaging/desktop.cjs')],{encoding:'utf8'});
for (const code of ['de','en','es','fr','it','nb','pl','sv']) assert.ok(catalogs[code],code);
for (const [code,language] of Object.entries(catalogs)) {
  assert.ok(language.name.trim() && !names.has(language.name), code);
  names.add(language.name);
  for (const id of language.aliases) {
    assert.ok(!aliases.has(id),id);
    aliases.add(id);
  }
  assert.deepEqual(Object.keys(language.messages).sort(),keys,code);
  for (const key of keys) {
    const value=language.messages[key];
    assert.ok(value.trim() && !/[<>\r\n]/.test(value),code+'.'+key);
    assert.deepEqual(fields(value),fields(catalogs.en.messages[key]),code+'.'+key);
  }
  for(const id of [code,...language.aliases]) {
    const suffix=id==='en'?'':'['+id+']';
    for (const key of ['desktop_tray','desktop_readonly','desktop_comment','desktop_keywords']) {
      const prefix=key==='desktop_keywords'?'HyperX;Alpha;':'';
      assert.ok(desktop.includes(suffix+'='+prefix+language.messages[key]+'\n'),id+'.'+key);
    }
  }
}
function requireKey(key) {
  assert.ok(Object.hasOwn(catalogs.en.messages,key),'Missing message '+key);
}
for (const [,key] of read('ui/index.html').matchAll(/data-(?:label|title|i18n)="(\w+)"/g)) requireKey(key);
for (const file of ['ui/app.js','ui/studio.js','ui/i18n.js']) {
  for (const [,key] of read(file).matchAll(/\b(?:t|text)\('(\w+)'(?=[,)])/g)) requireKey(key);
}
for (const [,name] of read('src/dsp.rs').matchAll(/^\s*\("([^"]+)",\s*\[/gm)) {
  requireKey('preset_'+name.toLowerCase().replaceAll(' ','_'));
}
for (const dir of ['src','src/audio_engine','src/desktop']) {
  for (const file of fs.readdirSync(path.join(root,dir)).filter(f=>f.endsWith('.rs'))) {
    const source=read(dir+'/'+file);
    for(const [,key] of source.matchAll(/"((?:err_|cli_|tray_|status_)\w+)"/g)) {
      requireKey(key);
      if (key.startsWith('status_') && key!=='status_connected') requireKey(key.replace('status_','hint_'));
    }
    for (const [,key] of source.matchAll(/\.text\("(\w+)"\)/g)) requireKey(key);
  }
}
console.log(names.size+' catalogs, '+keys.length+' messages each, placeholders, controls and KDE launcher OK');
