// Generate the launcher from the same catalogs as the main window.
const fs = require('node:fs');
const path = require('node:path');
const dir = path.resolve(__dirname, '../locales');
const codes = fs.readdirSync(dir).filter(name=>name.endsWith('.json')).map(name=>name.slice(0,-5)).sort();
const entries = codes.map(id=>[id,require(path.join(dir,id+'.json'))]);
const base = fs.readFileSync(path.join(__dirname,'local.hyperx.alpha.desktop.in'),'utf8');
process.stdout.write(base.replace(/^(\w+)=@(desktop_\w+)@$/gm, (_,field,key)=>{
  function line(code,catalog) {
    const value = catalog.messages[key];
    if (!value || /[\r\n\\]/.test(value)) throw new Error('Invalid launcher string '+code+'.'+key);
    const prefix = field==='Keywords' ? 'HyperX;Alpha;' : '';
    return field+(code ? '['+code+']' : '')+'='+prefix+value;
  }
  const lines = [line('',entries.find(([id])=>id==='en')[1])];
  for (const [id,catalog] of entries) {
    if (id!=='en') lines.push(line(id,catalog));
    for (const alias of catalog.aliases) lines.push(line(alias,catalog));
  }
  return lines.join('\n');
}));
