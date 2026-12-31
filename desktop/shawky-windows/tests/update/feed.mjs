// The update test's own keys and update file, in minisign's format:
//   feed.mjs <keys folder>                                              prints the public key
//   feed.mjs <keys folder> <version> <signed version> <address> <file> <output>
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';

const [dir, version, signedVersion, url, path, out] = process.argv.slice(2);
if (!existsSync(`${dir}/key.pem`)) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(`${dir}/key.pem`, generateKeyPairSync('ed25519').privateKey.export({ type: 'pkcs8', format: 'pem' }));
}
const key = createPrivateKey(readFileSync(`${dir}/key.pem`));
const raw = Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url');
const id = createHash('sha256').update(raw).digest().subarray(0, 8);
const base64 = (...parts) => Buffer.concat(parts.map((part) => Buffer.from(part))).toString('base64');

if (!version) {
  // The same comment as the real key, so that both have the same length.
  console.log(base64(`untrusted comment: minisign public key: CWS WhatsApp\n${base64('Ed', id, raw)}\n`));
} else {
  const signature = sign(null, createHash('blake2b512').update(readFileSync(path)).digest(), key);
  const trusted = `timestamp:${Math.floor(Date.now() / 1000)}\tfile:test\tversion:${signedVersion}`;
  const whole = sign(null, Buffer.concat([signature, Buffer.from(trusted)]), key);
  const text = `untrusted comment: test\n${base64('ED', id, signature)}\ntrusted comment: ${trusted}\n${base64(whole)}\n`;
  const entry = { url, signature: base64(text) };
  const platforms = Object.fromEntries(['windows-x86_64', 'darwin-aarch64', 'darwin-x86_64'].map((name) => [name, entry]));
  writeFileSync(out, JSON.stringify({ version, platforms }));
}
