import test from 'node:test';
import assert from 'node:assert/strict';
import {promises as fs} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {assertNativeQualification, NATIVE_CALLER, NATIVE_RELAYS} from './native-qualification.mjs';
import {createBuildWorkspace, removeBuildWorkspace} from './native-build-workspace.mjs';
import {candidateInputs, checkRun, INSTALLED_CANDIDATE_PATHS} from './workflow.mjs';
const source = 'a'.repeat(40);
const allowed = {NATIVE_SELF_HOSTED:'true', NATIVE_SELF_HOSTED_ENABLED:'true', NATIVE_REF_PROTECTED:'true',
  GITHUB_REPOSITORY:'Epiphytic/marmish', GITHUB_REF:'refs/heads/master', GITHUB_EVENT_NAME:'workflow_dispatch',
  GITHUB_WORKFLOW_REF:NATIVE_CALLER, SOURCE_COMMIT:source, GITHUB_SHA:source, TEST_COHORT:'matrix',
  TEST_RELAY:NATIVE_RELAYS.eu, CANDIDATE_RUN_ID:'123', CANDIDATE_RUN_ATTEMPT:'2'};
test('native runner mode is off by default, enabling requires every independent predicate', () => {
  for (const mode of [undefined, '', 'false']) assert.equal(assertNativeQualification({NATIVE_SELF_HOSTED:mode}), false);
  assert.equal(assertNativeQualification(allowed), true);
  for (const change of [
    {NATIVE_SELF_HOSTED:'TRUE'}, {NATIVE_SELF_HOSTED_ENABLED:undefined}, {NATIVE_REF_PROTECTED:'false'},
    {GITHUB_REPOSITORY:'fork/marmish'}, {GITHUB_REF:'refs/heads/feature'}, {GITHUB_EVENT_NAME:'push'},
    {GITHUB_WORKFLOW_REF:NATIVE_CALLER.replace('native-installed-qualification', 'oddlang-marmish')},
    {GITHUB_WORKFLOW_REF:NATIVE_CALLER.replace('@refs/heads/master', '@refs/heads/feature')},
    {SOURCE_COMMIT:'A'.repeat(40)}, {SOURCE_COMMIT:'b'.repeat(40)},
    {ODDLANG_IN_RUN:'true'}, {RELEASE_GATE:'true'}, {CANDIDATE_RUN_ID:'0'},
    {CANDIDATE_RUN_ATTEMPT:'-1'}, {TEST_COHORT:'benchmark'}, {TEST_RELAY:'wss://unreviewed.example/'},
    {RELAY_CHOICE:'__proto__'}, {RELAY_CHOICE:'wss://relay.eu.whitenoise.chat/'},
  ]) assert.throws(() => assertNativeQualification({...allowed, ...change}), undefined, JSON.stringify(change));
  assert.equal(assertNativeQualification({...allowed, RELAY_CHOICE:'us'}), true);
  assert.equal(candidateInputs(allowed).relay, NATIVE_RELAYS.eu);
  assert.throws(() => candidateInputs({...allowed, ODDLANG_IN_RUN:'true'}));
});
test('native mode retains ordinary completed cross-run candidate trust', () => {
  const c = candidateInputs(allowed);
  const run = {id:123,run_attempt:2,status:'completed',conclusion:'success',
    path:'.github/workflows/streaming-candidate.yml',event:'workflow_dispatch',head_branch:'master',
    head_repository:{full_name:'Epiphytic/marmish'},repository:{full_name:'Epiphytic/marmish'},head_sha:source};
  checkRun(run,c,undefined,INSTALLED_CANDIDATE_PATHS);
  for (const change of [{status:'in_progress'}, {run_attempt:1}, {conclusion:'failure'},
    {path:'.github/workflows/native-installed-qualification.yml'}, {head_sha:'b'.repeat(40)},
    {head_repository:{full_name:'fork/marmish'}}]) assert.throws(() => checkRun({...run,...change},c,undefined,INSTALLED_CANDIDATE_PATHS));
});
test('build workspace owns canonical private root and rejects foreign bindings or aliases', async () => {
  const parent = await fs.mkdtemp(path.join(await fs.realpath(os.tmpdir()), 'qualification-test-'));
  const env = {...allowed,GITHUB_RUN_ID:'44',GITHUB_RUN_ATTEMPT:'1',GITHUB_JOB:'package',NATIVE_SELF_HOSTED:'false'};
  try {
    const owned = await createBuildWorkspace(env,parent);
    assert.equal((await fs.stat(owned)).mode & 0o777, 0o700);
    await assert.rejects(removeBuildWorkspace({...env,GITHUB_RUN_ATTEMPT:'2'},owned,parent));
    const alias = path.join(parent,'alias'); await fs.symlink(owned,alias);
    await assert.rejects(removeBuildWorkspace(env,alias,parent));
    const outside = path.join(parent,'keep'); await fs.mkdir(outside);
    await fs.writeFile(path.join(outside,'untouched'),'ok');
    await fs.symlink(outside,path.join(owned,'external'));
    await fs.writeFile(path.join(owned,'partial-build'),'interrupted or failed build');
    await removeBuildWorkspace(env,owned,parent);
    assert.equal(await fs.readFile(path.join(outside,'untouched'),'utf8'),'ok');
    const second = await createBuildWorkspace(env,parent);
    assert.notEqual(second, owned);
    await removeBuildWorkspace(env,second,parent);
  } finally { await fs.rm(parent,{recursive:true,force:true}); }
});
test('checked workflows preserve disabled opt-in, one-wave load and least permissions', async () => {
  const read = name => fs.readFile(new URL(`../../.github/workflows/${name}`,import.meta.url),'utf8');
  const wrapper = await read('native-installed-qualification.yml');
  const build = await read('streaming-candidate.yml');
  for (const text of [wrapper,build]) {
    assert.match(text,/marmish-native-self-hosted-qualification/);
    assert.match(text,/cancel-in-progress: false/);
    assert.doesNotMatch(text,/(contents|actions|id-token): write/);
    assert.doesNotMatch(text,/secrets: inherit/);
  }
  assert.match(wrapper,/options: \[matrix, policy, autoexit, recovery, version-lifecycle\]/);
  assert.match(wrapper,/options: \[eu, us\]/);
  assert.match(wrapper,/release_gate: false/);
  assert.match(build,/native_self_hosted:[\s\S]*?default: false/);
  assert.match(build,/max-parallel: \$\{\{ inputs.native_self_hosted && 1 \|\| 3 \}\}/);
  assert.match(build,/github.ref_protected/);
  assert.match(build,/vars.MARMISH_NATIVE_SELF_HOSTED_ENABLED == 'true'/);
  for (const name of ['v02-installed.yml','v02-version-lifecycle.yml']) {
    const text = await read(name);
    assert.match(text,/native_self_hosted:[\s\S]*?default: false/);
    assert.match(text,/native-installed-qualification.yml@refs\/heads\/master/);
    assert.match(text,/github.ref_protected/);
    assert.match(text,/!inputs.oddlang_in_run/);
    assert.match(text,/inputs.source_commit == github.sha/);
    assert.match(text,/NATIVE_REF_PROTECTED: \$\{\{ github.ref_protected \}\}/);
    assert.match(text,/persist-credentials: false/);
    if (name.includes('lifecycle')) assert.match(text,/max-parallel: \$\{\{ inputs.native_self_hosted && 1 \|\| 3 \}\}/);
    else assert.doesNotMatch(text,/max-parallel:/);
  }
});
