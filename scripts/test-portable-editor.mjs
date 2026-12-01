// Exercise the packaged Windows editor and its stdio helper together, using a fresh WebView2 profile.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {chromium} from '@playwright/test';

const directory=path.resolve(process.argv[2]);
const profile=await fs.mkdtemp(path.join(os.tmpdir(),'compositor-release-'));
const probe=net.createServer();
await new Promise((resolve,reject)=>probe.once('error',reject).listen(0,'127.0.0.1',resolve));
const port=probe.address().port;
await new Promise(resolve=>probe.close(resolve));
const endpoint='http://127.0.0.1:'+port;
const app=spawn(path.join(directory,'Compositor.exe'),[],{cwd:directory,stdio:'ignore',
  env:{...process.env,WEBVIEW2_USER_DATA_FOLDER:profile,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
const helper=spawn(path.join(directory,'CompositorMcp.exe'),[],{cwd:directory,stdio:['pipe','pipe','inherit']});
const lines=createInterface({input:helper.stdout})[Symbol.asyncIterator]();
let next=0;
async function rpc(method,params={}) {
  const id=++next;
  helper.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');
  const result=await lines.next();assert.ok(!result.done,'MCP helper quit');
  const reply=JSON.parse(result.value);assert.equal(reply.id,id);assert.ok(!reply.error,JSON.stringify(reply.error));return reply.result;
}
const call=(name,args={})=>rpc('tools/call',{name,arguments:args});
const checked=result=>{assert.ok(!result.isError,JSON.stringify(result));return JSON.parse(result.content[0].text);};
let browser, page;
const failure=setTimeout(()=>{app.kill();helper.kill();process.exitCode=1;},100000);
try {
  const init=await rpc('initialize',{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'release-test',version:'1'}});
  assert.equal(init.protocolVersion,'2025-06-18');assert.equal((await rpc('tools/list')).tools.length,30);
  const deadline=Date.now()+30000;
  while(Date.now()<deadline){
    if(app.exitCode!==null)throw Error('Portable GUI exited with '+app.exitCode);
    if(await fetch(endpoint+'/json/version').then(r=>r.ok).catch(()=>false))break;
    await delay(250);
  }
  browser=await chromium.connectOverCDP(endpoint,{timeout:10000});
  const context=browser.contexts()[0];
  page=context.pages()[0]??await context.waitForEvent('page');
  page.on('pageerror', error => console.error('Portable editor:',error.message));
  await page.getByTestId('engine-ready').waitFor();
  assert.equal((await call('list_projects')).isError,true);
  const settings=async()=>{
    await page.getByRole('button',{name:'File',exact:true}).click();
    await page.getByTestId('menu-settings').click();
  };
  await settings();
  const toggle=page.getByRole('checkbox',{name:/Allow local MCP/});
  const configuration=page.getByLabel('MCP client configuration');
  // Native IPC commits the preference asynchronously. Click once, then wait for its outcome.
  assert.equal(await toggle.isChecked(),false);
  await toggle.click();
  await configuration.waitFor();
  assert.equal(await toggle.isChecked(),true);
  await page.getByRole('button',{name:'Done',exact:true}).click();
  const projects=checked(await call('new_project',{width:64,height:48}));
  const project_id=projects.active_project_id;assert.ok(project_id);
  const fixture=path.resolve('app/tests/fixtures/movies/red-blue.mp4');
  checked(await call('import_media',{project_id,path:fixture}));
  const timeline=page.getByRole('region',{name:'Linked movie'});
  await timeline.waitFor();
  await timeline.getByRole('button',{name:'Last movie frame'}).click();
  await page.waitForFunction(()=>Number(document.querySelector('.movie-timeline output')?.textContent?.split('/')[0])>.7);
  const project=checked(await call('get_project',{project_id}));
  assert.ok(project.layers.some(l=>l.movie?.seconds>.7),'full frame persisted in editor');
  const png=path.join(profile,'received.png');
  checked(await call('export_png',{project_id,path:png}));
  assert.equal((await fs.readFile(png)).subarray(1,4).toString(),'PNG');
  assert.equal((await call('export_png',{project_id,path:png})).isError,true);
  await settings();
  await configuration.waitFor();
  assert.equal(await toggle.isChecked(),true);
  await toggle.click();
  await configuration.waitFor({state:'hidden'});
  assert.equal(await toggle.isChecked(),false);
  assert.equal((await call('list_projects')).isError,true);
  console.log('Verified packaged MCP handshake, default-off and revocation, WebView2 movie import and capture, PNG export and overwrite protection.');
} catch (error) {
  if(page && !page.isClosed()) {
    const alerts=await page.getByRole('alert').allTextContents().catch(()=>[]);
    if(alerts.length) console.error('Editor alerts:',alerts);
  }
  throw error;
} finally {
  clearTimeout(failure);helper.stdin.end();
  try{await browser?.close();}finally{app.kill();helper.kill();}
}
