Ed25519 (RFC 8032 signatures) from https://github.com/orlp/ed25519 (master, the tarball's
sha256 c11c0f6c55ad26d4f4168ef666bd42b69d223722a27467742384da08b0963d1e), a compact
derivative of the public-domain ref10 implementation (SUPERCOP), under the zlib license (see
LICENSE). Used by `std/crypto`'s Ed25519 (#69), since Mbed TLS 3.6 has no EdDSA.

Only these files of `src/` are kept, unmodified: ed25519.h, fe.c, fe.h, fixedint.h, ge.c,
ge.h, precomp_data.h, sc.c, sc.h, sha512.c, sha512.h, keypair.c, sign.c, verify.c. Left out:
seed.c (pikoc seeds keys from its own random generator), key_exchange.c, add_scalar.c.
