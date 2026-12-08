// Track the exact archive and test boundaries of the nonpublishing manual workflow.
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import assert from 'node:assert/strict';

const read = name => readFileSync(new URL('../../.github/workflows/' + name, import.meta.url), 'utf8');
const workflow = read('oddlang-marmish.yml');

test('manual Oddlang qualification binds native targets, iteration and input artifacts', () => {
  assert.match(workflow,/^on:\n  workflow_dispatch:/m);
  assert.doesNotMatch(workflow,/^  (push|pull_request|workflow_run):|write-all|contents: write|secrets: inherit/m);
  assert.match(workflow,/github\.ref == 'refs\/heads\/master'/);
  for (const labels of ['Linux, X64, bel-ci','Linux, ARM64, laptop-ci','macOS, ARM64, laptop-ci'])
    assert.ok(workflow.includes('[self-hosted, '+labels+']'));
  assert.match(workflow,/version=\$version-odd\.\$GITHUB_RUN_NUMBER/);
  assert.match(workflow,/shasum -a 256 -c SHA256SUMS/);
  assert.deepEqual([...workflow.matchAll(/^    uses: \.\/\.github\/workflows\/([^\n]+)$/gm)].map(m=>m[1]).sort(),
    ['streaming-installed.yml','v02-installed.yml','v02-native.yml','v02-version-lifecycle.yml']);
  for (const file of ['streaming-installed.yml','v02-installed.yml','v02-version-lifecycle.yml','v02-native.yml']) {
    assert.ok(workflow.includes('uses: ./.github/workflows/' + file + '\n    with:\n      oddlang_in_run: true'));
    const called = read(file);
    for (const line of called.split('\n').filter(line=>line.trimStart().startsWith('runs-on:'))) {
      const selector = ['v02-installed.yml','v02-version-lifecycle.yml'].includes(file)
        ? '(inputs.oddlang_in_run || inputs.native_self_hosted) &&' : 'inputs.oddlang_in_run &&';
      assert.ok(line.includes(selector) && line.includes('"group":"epiphytic-ci"'));
    }
  }
  for (const cohort of ['copy-interrupt-put','copy-interrupt-get','edge-rsync','edge-copy','edge-stream',
    'rsync-matrix','stream-matrix','copy-matrix','benchmark','recovery','policy','uptime','autoexit']) {
    assert.ok(workflow.includes(cohort));
  }
});
