// Optional offline UI test. The browser only sees an in-memory Tauri bridge.
const { chromium } = require('playwright-core');
const path = require('node:path');
const assert = require('node:assert/strict');

async function run(browser) {
  const page = await browser.newPage({colorScheme:'dark'});
  page.setDefaultTimeout(3000);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
  const dir = path.resolve(__dirname, '../ui');
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    const file = path.resolve(dir, '.' + url.pathname);
    if (url.hostname !== 'alpha.test' || !file.startsWith(dir + path.sep)) {
      errors.push('Unexpected request: ' + url);
      return route.abort();
    }
    return route.fulfill({ path: file });
  });
  await page.addInitScript(() => {
    const data = {
      mode:'live', revision:1, completed:0, version:'0.2.3', error:null,
      mixer:{input:{serial:'2',percent:90,muted:false},output:{serial:'1',percent:70,muted:false}},
      state:{status:'connected', generation:2, last_sync:1789384421, receiver_firmware:'4.1.0.7',
        cable:{product:'03f0:0b8d', revision:'3.1.0.7'},
        headset:{battery:75, charging:true, boom:true, muted:false, sidetone:false, level:-4, voice:true, timer:30}}
    };
    window.sent = [];
    let receive,studioEvent;
    const profiles=[{name:'Flat',gains_db:Array(10).fill(0)},{name:'Gaming',gains_db:[1,-1.4,-1.4,.8,2,3.4,4.3,2.5,0,-2.7]}];
    const studio={revision:0,engine:{active:false,channels:0,source_channels:2},audio:{enabled:false,profile:'Flat',gains_db:profiles[0].gains_db,custom:[],spatial:'stereo',ambience:70},
      alerts:{early:false,low:true,critical:false,full:false},remaining_hours:null,warning:null,plan:{preamp_db:0,gains_db:Array(10).fill(0)}};
    window.studioData=studio;
    window.testState = data;
    window.publishTest = () => { data.revision++; receive({ payload:structuredClone(data) }); };
    window.__TAURI__ = {
      event:{listen:async (key,cb) => { if(key==='alpha-state')receive = cb;else if(key==='alpha-studio') studioEvent=cb;else throw Error('Unknown event'); }},
      core:{invoke:async (name,args) => {
        if (name==='snapshot') return structuredClone(data);
        if (name==='studio_snapshot') return structuredClone([studio,profiles]);
        if (name==='studio_change') {
          if(data.mode==='read_only') throw Error('Unexpected edit');
          const {kind,value:v}=args.edit;
          if(window.delayStudio)await new Promise(r=>{window.studioAck=r;});
          const a=studio.audio;
          if(kind==='alerts')studio.alerts=v;
          if(kind==='audio'){
            if(v.action==='enable')a.enabled=v.enabled;
            if(v.action==='spatial')a.spatial=v.spatial;
            if(v.action==='ambience')a.ambience=v.amount;
            if(v.action==='select'){a.profile=v.name;a.gains_db=[...profiles,...a.custom].find(p=>p.name===v.name).gains_db;}
            if(v.action==='gains'){a.profile='';a.gains_db=v.gains_db;}
            if(v.action==='save'){a.custom=a.custom.filter(p=>p.name!==v.name);a.custom.push({name:v.name,gains_db:a.gains_db});a.profile=v.name;}
            if(v.action==='rename'){a.custom.find(p=>p.name===v.name).name=v.new_name;a.profile=v.new_name;}
            if(v.action==='delete'){a.custom=[];a.profile='';}
          }
          studio.plan.preamp_db=a.enabled?-6.5:0;
          studio.engine.active=a.enabled||a.spatial!=='stereo';studio.engine.channels={'5.1':6,'7.1':8,stereo:2}[a.spatial];
          studio.revision++;studioEvent({payload:structuredClone(studio)});return structuredClone(studio);
        }
        if(name==='mixer'){
          const {control,value}=args.setting;
          const ep=data.mixer[control==='output'?'output':'input'];
          if(args.serial!==ep.serial||args.generation!==data.state.generation)throw Error('wrong mixer');
          if(control==='system_mute') ep.muted=value;else ep.percent=value;
          window.sent.push([control,value]);
        } else if (name==='configure') {
          if (args.generation!==data.state.generation || data.mode==='read_only') throw Error('Forbidden command');
          if (window.delayAck) {
            window.publishTest();
            await new Promise(resolve => { window.completeChange = resolve; });
          }
          const {control,value} = args.setting;
          window.sent.push([control,value]);
          data.state.headset[control==='mic_mute'?'muted':control] = value;
        } else if (name!=='refresh') throw Error('Unexpected request');
        data.completed++; window.publishTest();
      }}
    };
  });

  await page.goto('http://alpha.test/index.html');
  await page.evaluate(() => document.fonts.ready);
  const text = id => page.locator('#'+id).textContent();
  const updates = () => page.evaluate(() => window.sent);
  const sample = async (label) => {
    if (process.env.SHOTS) await page.screenshot({path:path.join(process.env.SHOTS,label+'.png'),fullPage:true});
  };
  const views = [[320,680],[390,844],[550,520],[720,590],[820,640],[1280,800],[960,720],[920,672]];
  for (const [width,height] of views) {
    await page.setViewportSize({width,height});
    const result = await page.evaluate(() => ({
      width:document.documentElement.scrollWidth,
      height:document.documentElement.scrollHeight,
      images:[...document.images].every(x=>x.naturalWidth>0),
      icons:[...document.querySelectorAll('svg use')].filter(s=>s.getBoundingClientRect().width>0).length,
      fonts:[...document.fonts].every(font=>font.status==='loaded'),
      title:document.querySelector('h1').getBoundingClientRect().right
    }));
    assert.equal(result.width,width);
    assert.ok(result.images && result.fonts && result.icons>=5,JSON.stringify(result));
    if (width>=720) assert.equal(result.height,height,JSON.stringify(result));
    await sample('dark-'+width);
  }
  assert.deepEqual(await updates(),[]);
  assert.equal(await text('output-percent'),'70%');
  await page.locator('#audio-tab').click();
  await page.locator('#profile').selectOption('Gaming');
  await page.locator('#eq-on').click();
  for(const [width,height] of views){
    await page.setViewportSize({width,height});
    const result=await page.evaluate(()=>({w:document.documentElement.scrollWidth,h:document.documentElement.scrollHeight}));
    assert.equal(result.w,width);
    if(width>=720)assert.equal(result.h,height,JSON.stringify(result));
    await sample('audio-'+width);
  }
  assert.equal(await page.locator('#band-6').inputValue(),'4.3');
  await page.locator('#band-6').press('ArrowUp');
  assert.equal(await page.locator('#band-6').inputValue(),'4.4');
  assert.equal(await page.locator('#profile').inputValue(),'');
  await page.evaluate(()=>{window.delayStudio=true;});
  await page.locator('#band-0').press('ArrowUp');
  await page.locator('#band-1').press('ArrowUp');
  assert.equal(await page.locator('#profile').isDisabled(),true);
  await page.evaluate(()=>{window.delayStudio=false; window.studioAck();});
  await page.waitForFunction(()=>window.studioData.audio.gains_db[1]===-1.3);
  assert.equal(await page.locator('#band-0').inputValue(),'1.1');
  await page.locator('#save-profile').click();
  await page.locator('#profile-name').fill('<Prova>');
  await page.locator('#profile-confirm').click();
  assert.equal(await page.locator('#profile').inputValue(),'<Prova>');
  await page.locator('#manage-profile').click();
  await page.locator('#profile-name').fill('Nuovo');
  await page.locator('#profile-confirm').click();
  assert.equal(await page.locator('#profile').inputValue(),'Nuovo');
  await page.locator('#manage-profile').click();
  await page.locator('#delete-profile').click();
  await page.locator('#delete-profile').click();
  assert.equal(await page.locator('#manage-profile').isHidden(),true);
  await page.locator('#flat').click();
  for(const mode of ['5.1','7.1','stereo']) {
    await page.locator('[name=spatial][value="'+mode+'"]+span').click();
    assert.equal(await page.evaluate(()=>studioData.audio.spatial),mode);
    assert.ok((await text('graph')).includes('Sorgente stereo'));
    const room=page.locator('#ambience');
    assert.equal(await room.isVisible(),mode!=='stereo');
    assert.equal(await room.isDisabled(),mode==='stereo');
    if(mode!=='stereo')assert.match(await text('spatial-info'),/due canali/);
    if(mode==='5.1') {
      assert.equal(await text('ambience-percent'),'70%');
      await page.evaluate(()=>{window.delayStudio=true;});
      await room.press('ArrowRight');
      await room.press('ArrowRight');
      await room.press('ArrowRight');
      assert.equal(await page.locator('#eq-on').isDisabled(),true);
      assert.equal(await text('ambience-percent'),'73%');
      await page.evaluate(()=>{window.delayStudio=false;window.studioAck();});
      await page.waitForFunction(()=>window.studioData.audio.ambience===73);
    } else if(mode==='7.1') {
      assert.equal(await room.inputValue(),'73');
      assert.match(await text('spatial-info'),/laterali/);
      for(const [width,height] of views){
        await page.setViewportSize({width,height});
        const result=await page.evaluate(()=>({w:document.documentElement.scrollWidth,h:document.documentElement.scrollHeight}));
        await sample('surround-'+width);
        assert.equal(result.w,width);
        if(width>=720)assert.equal(result.h,height,JSON.stringify(result));
      }
      await room.press('Home');
      assert.match(await text('spatial-info'),/spento/);
      assert.equal(await text('ambience-percent'),'0%');
      await room.press('End');
      assert.equal(await text('ambience-percent'),'100%');
    }
  }
  await page.locator('#overview-tab').click();
  await page.locator('#settings').click();
  await page.locator('#critical').click();
  assert.equal(await page.evaluate(()=>studioData.alerts.critical),true);
  await page.keyboard.press('Escape');
  assert.equal(await text('charge'),'In carica');
  assert.equal(await page.locator('#power').isVisible(),true);
  await page.locator('#about').click();
  assert.equal(await text('firmware'),'4.1.0.7');
  assert.equal(await text('revision'),'3.1.0.7');
  await page.keyboard.press('Escape');
  await page.locator('#settings').click();
  await page.locator('[name=theme][value=light]+span').click();
  await page.keyboard.press('Escape');
  await page.reload();
  await page.evaluate(() => document.fonts.ready);
  assert.equal(await page.locator('html').getAttribute('data-theme'),'light');
  await sample('light');
  assert.equal(await page.locator('#level').isDisabled(),true);
  await page.evaluate(() => { window.delayAck = true; });
  await page.locator('#sidetone').click();
  assert.equal(await page.locator('#voice').isDisabled(), true);
  assert.equal(await page.locator('#sidetone').getAttribute('aria-checked'),'false');
  await page.evaluate(() => { window.delayAck = false; window.completeChange(); });
  await page.locator('#level').press('ArrowRight');
  await page.locator('#voice').click();
  for (const n of [0,20,10,30]) await page.locator('[name=minutes][value="'+n+'"]+span').click();
  await page.locator('#refresh').click();
  const expected = [['sidetone',true],['level',-3],['voice',false],['timer',0],['timer',20],['timer',10],['timer',30]];
  assert.deepEqual(await updates(),expected);
  await page.evaluate(()=>{
    const slider=document.getElementById('output');
    slider.value=95;
    slider.dispatchEvent(new Event('input'));
    window.testState.mixer.output.serial='8';
    window.publishTest();
    slider.dispatchEvent(new Event('change'));
  });
  assert.deepEqual(await updates(),expected);
  assert.equal(await page.locator('#output').inputValue(),'70');
  const rect=await page.locator('#mic-toggle').boundingBox();
  await page.mouse.move(rect.x+rect.width/2,rect.y+rect.height/2);
  await page.mouse.down();
  await page.evaluate(()=>{window.testState.state.headset.muted=true; window.publishTest();});
  await page.mouse.up();
  assert.deepEqual(await updates(),expected);
  await page.evaluate(()=>{window.testState.state.headset.muted=false; window.publishTest();});
  await page.locator('#mic-toggle').click();
  assert.equal(await page.locator('#input').isDisabled(),true);
  await page.locator('#mic-toggle').click();
  await page.locator('#input').press('ArrowLeft');
  await page.locator('#output').press('ArrowRight');
  expected.push(['mic_mute',true],['mic_mute',false],['input',89],['output',71]);
  await page.locator('#about').click();
  await page.locator('#system-mute').click();
  await page.keyboard.press('Escape');
  assert.equal(await text('microphone'),'Mute in Linux');
  assert.equal(await page.locator('#input').isDisabled(),true);
  await page.locator('#mic-toggle').click();
  expected.push(['system_mute',true],['system_mute',false]);
  assert.equal(await text('microphone'),'Attivo');
  await page.evaluate(() => {window.testState.state.headset.muted=true; window.publishTest();});
  assert.equal(await text('microphone'),'Silenziato');
  assert.equal(await page.locator('#sidetone').getAttribute('aria-checked'),'true');
  assert.equal(await page.locator('#level').isDisabled(),true);
  await page.evaluate(() => {
    const h=window.testState.state.headset;
    h.boom=false;h.battery=0;h.charging=false;window.publishTest();
  });
  assert.equal(await text('microphone'),'Asta rimossa');
  assert.equal(await text('percent'),'0%');
  assert.equal(await text('charge'),'Cavo collegato');
  await page.evaluate(() => {window.testState.state.cable=null;window.publishTest();});
  assert.equal(await text('charge'),'A batteria');
  await page.evaluate(() => {window.testState.mode='read_only';window.publishTest();});
  assert.equal(await page.locator('#voice').isDisabled(),true);
  for(const id of ['eq-on','band-4','profile','spatial','ambience','alerts','mic-toggle','input','output']) assert.equal(await page.locator('#'+id).evaluate(el=>el.disabled),true,id);
  const states=['no_dongle','disconnected','busy','denied','unsupported','multiple','timeout','io_error'];
  for(const status of states) {
    await page.evaluate(status => {
      Object.assign(window.testState.state,{headset:{},status});
      window.testState.mode='live';window.publishTest();
    },status);
    assert.equal(await page.locator('#energy').isHidden(),true);
    for(const selector of ['#sidetone','#voice','#level','#timer input:first-of-type']) assert.equal(await page.locator(selector).first().isDisabled(),true,selector);
    assert.equal(await page.locator('#timer').evaluate(x=>x.disabled),true);
    if(status==='no_dongle') await sample('absent');
  }
  assert.deepEqual(await updates(),expected);
  assert.deepEqual(errors,[]);
  console.log(views.length+' sizes, themes, dialogs, commands, mute and '+states.length+' unavailable states OK');
}

(async () => {
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true,args:['--disable-background-networking','--disable-sync','--mute-audio']});
  try {await run(browser);} finally {await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1;});
