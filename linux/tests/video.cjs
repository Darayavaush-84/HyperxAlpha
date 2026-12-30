// Driven by video_lab.py only. The video is synthesized in the private runtime.
const { chromium } = require('playwright-core');
const fs = require('node:fs');
const assert = require('node:assert/strict');
const path = require('node:path');
const readline = require('node:readline');
const {HOME, PULSE_SERVER, XDG_RUNTIME_DIR, PIPEWIRE_REMOTE, CHROMIUM} = process.env;
assert.equal(PIPEWIRE_REMOTE, 'hyperx-alpha-lab');
assert.equal(HOME, XDG_RUNTIME_DIR);
assert.equal(PULSE_SERVER, 'unix:' + HOME + '/pulse/native');
assert(fs.statSync(HOME+'/pulse/native').isSocket());
(async () => {
  const browser = await chromium.launch({
    executablePath:CHROMIUM, headless:true,ignoreDefaultArgs:['--mute-audio'],
    args:['--disable-background-networking','--disable-sync','--alsa-output-device=null']
  });
  try {
    const page = await browser.newPage();
    await page.route('**/*',route=>route.abort());
    const clip = fs.readFileSync(path.join(HOME, 'test.webm')).toString('base64');
    await page.setContent('<video controls src="data:video/webm;base64,'+clip+'"></video>');
    await page.evaluate(async () => {
      const v = document.querySelector('video');
      window.pauses = 0;
      v.addEventListener('pause',()=>window.pauses++);
      await v.play();
    });
    fs.writeFileSync(HOME+'/playing','');
    for await(const line of readline.createInterface({input:process.stdin})) {
      if(line !== 'check') break;
      console.log(JSON.stringify(await page.evaluate(()=>{
        const v=document.querySelector('video');
        return {paused:v.paused,pauses:window.pauses,ended:v.ended,time:v.currentTime};
      })));
    }
  } finally {await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1;});
