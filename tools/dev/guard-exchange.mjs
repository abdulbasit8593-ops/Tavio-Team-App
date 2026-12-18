// Makes the key guard's secret together with the other side (a key exchange), so that the secret itself never
// travels in the open and is never printed. This is this computer's half.
//
//   node tools/dev/guard-exchange.mjs start  <private file>
//       prints this side's public half (safe to show); the private half goes to <private file>
//   node tools/dev/guard-exchange.mjs finish <private file> <other public half> <key file> <tag>
//       writes the secret to <key file> (never over a file that is there) and deletes the private half
//
// The other half runs where the Worker is uploaded (for example through Cloudflare's API, in code that has WebCrypto):
//   peer   = importKey('raw', <this side's public half>, ECDH P-256)
//   mine   = generateKey(ECDH P-256)
//   shared = deriveBits(ECDH with peer, 256 bits)
//   key    = SHA-256('tavio-key-guard exchange v1' + shared)       the Worker's secret GUARD_KEY, as base64
//   tag    = the first 16 hex of SHA-256('tavio-key-guard confirm v1' + key)
// It answers with its own public half and the tag, never with the key. (docs/v2/BUILD.md, "The guard on Cloudflare,
// as put there".)
import { createECDH, createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync, rmSync } from 'node:fs';

const [, , what, privFile, otherPub, keyFile, confirm] = process.argv;
const LABEL = 'tavio-key-guard exchange v1';
const CONFIRM = 'tavio-key-guard confirm v1';

if (what === 'start' && privFile) {
  if (existsSync(privFile)) {
    console.error('the private half is already there: nothing is made');
    process.exit(1);
  }
  const me = createECDH('prime256v1');
  me.generateKeys();
  writeFileSync(privFile, me.getPrivateKey('base64'), { flag: 'wx' });
  console.log('public half:', me.getPublicKey('base64'));
} else if (what === 'finish' && privFile && otherPub && keyFile && confirm) {
  if (existsSync(keyFile)) {
    console.error('the key file is already there: nothing is written');
    process.exit(1);
  }
  const me = createECDH('prime256v1');
  me.setPrivateKey(readFileSync(privFile, 'utf8').trim(), 'base64');
  const shared = me.computeSecret(Buffer.from(otherPub, 'base64'));
  const key = createHash('sha256').update(LABEL, 'utf8').update(shared).digest();
  const tag = createHash('sha256').update(CONFIRM, 'utf8').update(key).digest('hex').slice(0, 16);
  if (confirm !== tag) {
    console.error('the two sides did not make the same secret: nothing is written');
    process.exit(2);
  }
  writeFileSync(keyFile, key.toString('base64'), { flag: 'wx' });
  rmSync(privFile);
  console.log('secret written:', key.length, 'bytes; both sides agree; the private half is deleted');
} else {
  console.error('say: start <private file>   or: finish <private file> <other public half> <key file> <tag>');
  process.exit(1);
}
