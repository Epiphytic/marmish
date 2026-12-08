// Candidate build/render state only: never points at user profiles or caller paths.
import {promises as fs} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {assertNativeQualification} from './native-qualification.mjs';
function need(ok) { if (!ok) throw new Error('native_build_workspace'); }
function binding(env) {
  need(/^[1-9][0-9]{0,15}$/.test(env.GITHUB_RUN_ID ?? '') && /^[1-9][0-9]{0,15}$/.test(env.GITHUB_RUN_ATTEMPT ?? '')
    && /^[A-Za-z0-9_-]{1,100}$/.test(env.GITHUB_JOB ?? '') && /^[0-9a-f]{40}$/.test(env.GITHUB_SHA ?? ''));
  return `${env.GITHUB_RUN_ID}:${env.GITHUB_RUN_ATTEMPT}:${env.GITHUB_JOB}:${env.GITHUB_SHA}\n`;
}
export async function createBuildWorkspace(env, parent = os.tmpdir()) {
  assertNativeQualification(env, {candidate: true});
  const owner = binding(env);
  const canonical = await fs.realpath(parent);
  const root = await fs.mkdtemp(path.join(canonical, 'mnb.'));
  try {
    await fs.chmod(root, 0o700);
    await fs.writeFile(path.join(root, '.owner'), owner, {mode: 0o600, flag: 'wx'});
    return root;
  } catch (error) { await fs.rm(root, {recursive: true, force: true}); throw error; }
}
export async function removeBuildWorkspace(env, root, parent = os.tmpdir()) {
  const owner = binding(env);
  const canonical = await fs.realpath(parent);
  need(typeof root === 'string' && path.dirname(root) === canonical && /^mnb\.[A-Za-z0-9]{6}$/.test(path.basename(root)));
  const metadata = await fs.lstat(root);
  need(metadata.isDirectory() && !metadata.isSymbolicLink() && metadata.uid === process.getuid() && (metadata.mode & 0o777) === 0o700);
  need(await fs.realpath(root) === root);
  const marker = await fs.lstat(path.join(root, '.owner'));
  need(marker.isFile() && !marker.isSymbolicLink() && marker.nlink === 1 && marker.uid === process.getuid()
    && (marker.mode & 0o777) === 0o600 && marker.size === Buffer.byteLength(owner));
  need(await fs.readFile(path.join(root, '.owner'), 'utf8') === owner);
  // Only build products live here. Symlink entries are unlinked, never traversed.
  await fs.rm(root, {recursive: true});
  try { await fs.lstat(root); throw new Error('native_build_cleanup_failed'); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === 'init') {
    const root = await createBuildWorkspace(process.env);
    try {
      if (!process.env.GITHUB_ENV) throw new Error('native_build_environment');
      await fs.appendFile(process.env.GITHUB_ENV, `NATIVE_BUILD_ROOT=${root}\nCARGO_TARGET_DIR=${root}/product-target\n`);
    } catch (error) { await removeBuildWorkspace(process.env, root); throw error; }
  } else if (process.argv[2] === 'cleanup') await removeBuildWorkspace(process.env, process.env.NATIVE_BUILD_ROOT);
  else throw new Error('native_build_mode');
}
