// Checks a release archive's signature against the public key the app carries (decision 0050),
// before anything is published.
//
// The release key's private half is a secret; its public half is SUPublicEDKey in
// Updates.plist. If they ever disagreed, every installed app would refuse every update, and
// nothing would say so. This checks the signature as Sparkle in the app will: EdDSA (Ed25519)
// over the archive's bytes.
//
//   node scripts/release/verify-signature.mjs <archive> <base64 signature> <Updates.plist>

import { createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** The DER prefix of an Ed25519 public key as SubjectPublicKeyInfo (RFC 8410). */
const SPKI_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

/** The public key in an Updates.plist. */
export function publicKey(plist) {
  const base64 = plist.match(/<key>SUPublicEDKey<\/key>\s*<string>([A-Za-z0-9+/=]+)<\/string>/)?.[1];
  const raw = base64 === undefined ? null : Buffer.from(base64, "base64");
  if (raw === null || raw.length !== 32) {
    throw new Error("Updates.plist has no Ed25519 public key in SUPublicEDKey");
  }
  return createPublicKey({ key: Buffer.concat([SPKI_PREFIX, raw]), format: "der", type: "spki" });
}

/** Whether `signature` (base64) signs `data` under the key in `plist`. */
export function signs(data, signature, plist) {
  return verify(null, data, publicKey(plist), Buffer.from(signature, "base64"));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [archive, signature, plist] = process.argv.slice(2);
  if (plist === undefined) {
    console.error("usage: verify-signature.mjs <archive> <base64 signature> <Updates.plist>");
    process.exit(2);
  }
  if (!signs(readFileSync(archive), signature, readFileSync(plist, "utf8"))) {
    console.error(
      `${archive}'s signature does not match SUPublicEDKey in ${plist}: ` +
        "the SPARKLE_PRIVATE_KEY secret and the key in the repository are not a pair",
    );
    process.exit(1);
  }
  console.log(`${archive} is signed with the release key the app carries`);
}
