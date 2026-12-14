import test from 'node:test';
import assert from 'node:assert/strict';
import {promises as fs} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {reproduce, loadInspection, rendererEnvironment} from './release-render.mjs';
import {writeInspection} from './release-candidate.mjs';
import {expectedArtifacts, releaseNames, releaseReportNames, STATIC_LAYOUT, inventoryDigest as sha} from './release-schema.mjs';
async function fixture(layout) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(),'marmish-render-test-'));
  const version=layout?'0.3.3':'0.2.3', candidate={run_id:'12',run_attempt:'1'};
  const payload = new Map(releaseNames(version,layout).map(name=>[name,Buffer.from(name)]));
  const bootstrap = Buffer.from('#!/bin/sh\nexit 0\n'), renderer = Buffer.from('renderer');
  const artifactNames=layout?expectedArtifacts(candidate.run_id,candidate.run_attempt,layout):['artifact'];
  const inventory = {schema:layout?2:1,...(layout?{layout}:{}),repository:'Epiphytic/marmish',publisher_sha:'a'.repeat(40),source:'a'.repeat(40),version,
    candidate,artifacts:artifactNames.map((name,index)=>({id:index+1,name,digest:`sha256:${'b'.repeat(64)}`})),
    assets:[...payload].map(([name,b])=>({name,size:b.length,sha256:sha(b)})),bootstrap_sha256:sha(bootstrap),reports:releaseReportNames(version,candidate,layout).map(name=>({name,sha256:'c'.repeat(64)}))};
  const inputs=path.join(root,'inputs'),hash=await writeInspection({skip:false,inventory,payload,bootstrap,renderer},inputs);
  return {root,inputs,hash,bootstrap};
}
test('renderer environment excludes tokens, action command files and arbitrary inherited state',()=>{
  assert.deepEqual(rendererEnvironment({HOME:'/tmp/home',TMPDIR:'/tmp',LANG:'C',PATH:'/evil',GH_TOKEN:'secret',ACTIONS_RUNTIME_TOKEN:'secret',GITHUB_OUTPUT:'/verdict',GITHUB_ENV:'/env'}),
    {PATH:'/usr/bin:/bin:/usr/sbin:/sbin',HOME:'/tmp/home',TMPDIR:'/tmp',LANG:'C'});
});
test('the authenticated five-target inventory explicitly opts into static pin rendering',async()=>{
  const f=await fixture(STATIC_LAYOUT);
  try {
    await reproduce(f.inputs,f.hash,path.join(f.root,'out'),{},(file,args)=>{
      if (!file.endsWith('marmish-release-tool')) return;
      assert.equal(args.at(-1),'--with-static');
      requireWrite(args[args.indexOf('--output')+1],f.bootstrap);
    });
  } finally {await fs.rm(f.root,{recursive:true,force:true});}
});
test('tokenless renderer validates every pin before execution and requires exact reproduced bytes',async()=>{
  const f=await fixture();const calls=[];
  try {
    await reproduce(f.inputs,f.hash,path.join(f.root,'out'),{HOME:f.root,GH_TOKEN:'sentinel',GITHUB_OUTPUT:'sentinel'},(file,args,options)=>{
      calls.push({file,args,options});
      assert.equal(options.env.GH_TOKEN,undefined);assert.equal(options.env.GITHUB_OUTPUT,undefined);
      if (file.endsWith('marmish-release-tool')) return requireWrite(args[args.length-1],f.bootstrap);
    });
    assert.equal(calls.length,2);assert.equal(calls[1].file,'/bin/sh');assert.equal(calls[1].args[0],'-n');
    const r=JSON.parse(await fs.readFile(path.join(f.root,'out','render.json')));assert.equal(r.inspection_sha256,f.hash);
    await fs.chmod(path.join(f.inputs,'renderer','marmish-release-tool'),0o600);
    await fs.writeFile(path.join(f.inputs,'renderer','marmish-release-tool'),'changed');
    await assert.rejects(loadInspection(f.inputs,f.hash),/renderer_mismatch/);
  } finally {await fs.rm(f.root,{recursive:true,force:true});}
});
// execFileSync injection must remain synchronous like the real subprocess API.
import {writeFileSync} from 'node:fs';
function requireWrite(file,bytes) {writeFileSync(file,bytes,{flag:'wx'});return Buffer.alloc(0);}
test('digest tampering and renderer mismatch cannot produce a trusted render report',async()=>{
  const f=await fixture();
  try {
    await assert.rejects(loadInspection(f.inputs,'0'.repeat(64)),/digest_mismatch/);
    await assert.rejects(reproduce(f.inputs,f.hash,path.join(f.root,'out'),{},(_file,args)=>requireWrite(args.at(-1),Buffer.from('wrong'))),/reproduction_mismatch/);
    await assert.rejects(fs.access(path.join(f.root,'out','render.json')));
  } finally {await fs.rm(f.root,{recursive:true,force:true});}
});
