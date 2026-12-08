// CI control policy only. Does not authorize organization runners by itself.
import {appendFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
export const NATIVE_RELAYS = Object.freeze({eu: 'wss://relay.eu.whitenoise.chat/', us: 'wss://relay.us.whitenoise.chat/'});
export const NATIVE_COHORTS = Object.freeze(['matrix', 'policy', 'autoexit', 'recovery', 'version-lifecycle']);
export const NATIVE_CALLER = 'Epiphytic/marmish/.github/workflows/native-installed-qualification.yml@refs/heads/master';
function need(ok) { if (!ok) throw new Error('native_qualification_not_authorized'); }
export function assertNativeQualification(env, {candidate = false} = {}) {
  if ([undefined, '', 'false'].includes(env.NATIVE_SELF_HOSTED)) return false;
  need(env.NATIVE_SELF_HOSTED === 'true' && env.NATIVE_SELF_HOSTED_ENABLED === 'true'
    && env.NATIVE_REF_PROTECTED === 'true' && env.GITHUB_REPOSITORY === 'Epiphytic/marmish'
    && env.GITHUB_REF === 'refs/heads/master' && env.GITHUB_EVENT_NAME === 'workflow_dispatch'
    && /^[0-9a-f]{40}$/.test(env.SOURCE_COMMIT ?? '') && env.SOURCE_COMMIT === env.GITHUB_SHA
    && !['true'].includes(env.ODDLANG_IN_RUN) && !['true'].includes(env.RELEASE_GATE)
    && env.GITHUB_WORKFLOW_REF === (candidate
      ? 'Epiphytic/marmish/.github/workflows/streaming-candidate.yml@refs/heads/master' : NATIVE_CALLER));
  if (candidate) return true;
  need(NATIVE_COHORTS.includes(env.TEST_COHORT));
  for (const name of ['CANDIDATE_RUN_ID', 'CANDIDATE_RUN_ATTEMPT']) need(/^[1-9][0-9]{0,15}$/.test(env[name] ?? ''));
  if (env.RELAY_CHOICE !== undefined) need(Object.hasOwn(NATIVE_RELAYS, env.RELAY_CHOICE));
  else need(Object.values(NATIVE_RELAYS).includes(env.TEST_RELAY));
  return true;
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assertNativeQualification(process.env);
  if (!process.env.GITHUB_OUTPUT || !Object.hasOwn(NATIVE_RELAYS, process.env.RELAY_CHOICE)) throw new Error('native_qualification_output');
  await appendFile(process.env.GITHUB_OUTPUT, `relay=${NATIVE_RELAYS[process.env.RELAY_CHOICE]}\n`);
}
