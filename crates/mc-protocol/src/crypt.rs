//! `CryptManager`, and the ciphers `NetworkManager.enableEncryption` puts on
//! the connection (`NettyEncryptingDecoder` / `NettyEncryptingEncoder` with
//! `CryptManager.func_151229_a`'s `AES/CFB8/NoPadding`).
//!
//! The reference client gets these algorithms from the JDK; they are
//! implemented here: SHA-1 for the server id hash, RSA with PKCS #1 v1.5
//! padding (`Cipher.getInstance("RSA")`) for the encryption response, and
//! AES-128 in CFB-8 mode, keyed and seeded with the shared secret, for
//! everything after it.

use num_bigint::BigUint;
use std::io::{self, Read, Write};

/// Why a key or a cipher operation failed.
#[derive(Debug, thiserror::Error)]
pub enum CryptError {
    /// `CryptManager.decodePublicKey`: "Public key reconstitute failed!"
    #[error("Public key reconstitute failed! ({0})")]
    BadKey(&'static str),
    /// `IllegalBlockSizeException`: more than the key can carry.
    #[error("Data must not be longer than {0} bytes")]
    TooLong(usize),
    /// `SecureRandom` could not be seeded.
    #[error("No random source: {0}")]
    Random(String),
}

/// `SecureRandom.nextBytes`.
pub fn random_bytes(buf: &mut [u8]) -> Result<(), CryptError> {
    getrandom::fill(buf).map_err(|e| CryptError::Random(e.to_string()))
}

/// `CryptManager.createNewSharedKey`: a random 128-bit AES key.
pub fn new_shared_key() -> Result<[u8; 16], CryptError> {
    let mut key = [0u8; 16];
    random_bytes(&mut key)?;
    Ok(key)
}

// --- SHA-1 -----------------------------------------------------------------

/// `MessageDigest.getInstance("SHA-1")`.
#[derive(Clone)]
pub struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    used: usize,
    length: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub fn new() -> Self {
        Sha1 {
            state: [
                0x6745_2301,
                0xEFCD_AB89,
                0x98BA_DCFE,
                0x1032_5476,
                0xC3D2_E1F0,
            ],
            block: [0; 64],
            used: 0,
            length: 0,
        }
    }

    /// `MessageDigest.update`.
    pub fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        while !data.is_empty() {
            let take = (64 - self.used).min(data.len());
            self.block[self.used..self.used + take].copy_from_slice(&data[..take]);
            self.used += take;
            data = &data[take..];
            if self.used == 64 {
                sha1_compress(&mut self.state, &self.block);
                self.used = 0;
            }
        }
    }

    /// `MessageDigest.digest`.
    pub fn finish(mut self) -> [u8; 20] {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.used != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut out = [0u8; 20];
        for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *chunk = word.to_be_bytes();
        }
        out
    }
}

fn sha1_compress(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 80];
    for (wi, chunk) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *wi = u32::from_be_bytes(*chunk);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, &wi) in w.iter().enumerate() {
        let (f, k) = match i {
            0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
            20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
            _ => (b ^ c ^ d, 0xCA62_C1D6),
        };
        let t = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(wi);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = t;
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(v);
    }
}

/// `new BigInteger(digest).toString(16)`: the digest read as a signed
/// big-endian number, in lowercase hex without leading zeros.
pub fn java_hex_digest(digest: &[u8]) -> String {
    let negative = digest.first().is_some_and(|b| b & 0x80 != 0);
    let mut magnitude = digest.to_vec();
    if negative {
        // Two's complement: invert and add one.
        let mut carry = true;
        for b in magnitude.iter_mut().rev() {
            *b = !*b;
            if carry {
                let (v, c) = b.overflowing_add(1);
                *b = v;
                carry = c;
            }
        }
    }
    let hex: String = magnitude.iter().map(|b| format!("{b:02x}")).collect();
    let digits = match hex.trim_start_matches('0') {
        "" => "0",
        d => d,
    };
    if negative {
        format!("-{digits}")
    } else {
        digits.to_string()
    }
}

/// `String.getBytes("ISO_8859_1")`: anything outside Latin-1 becomes `?`.
fn iso_8859_1(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// `new BigInteger(CryptManager.getServerIdHash(serverId, publicKey,
/// secretKey)).toString(16)`: what `NetHandlerLoginClient` tells the
/// session service it is joining. `public_key` is the key's X.509 encoding
/// (`PublicKey.getEncoded`), as the server sent it.
pub fn server_id_hash(server_id: &str, public_key: &[u8], secret: &[u8]) -> String {
    let mut sha = Sha1::new();
    sha.update(&iso_8859_1(server_id));
    sha.update(secret);
    sha.update(public_key);
    java_hex_digest(&sha.finish())
}

// --- RSA -------------------------------------------------------------------

/// `1.2.840.113549.1.1.1`, rsaEncryption.
const RSA_ENCRYPTION: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

/// One DER element: its tag, its contents and what follows it.
fn der(input: &[u8]) -> Result<(u8, &[u8], &[u8]), CryptError> {
    let (&tag, rest) = input.split_first().ok_or(CryptError::BadKey("truncated"))?;
    let (&first, rest) = rest.split_first().ok_or(CryptError::BadKey("truncated"))?;
    let (len, rest) = if first < 0x80 {
        (first as usize, rest)
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return Err(CryptError::BadKey("bad length"));
        }
        let len = rest[..n].iter().fold(0usize, |a, &b| a << 8 | b as usize);
        (len, &rest[n..])
    };
    if rest.len() < len {
        return Err(CryptError::BadKey("truncated"));
    }
    Ok((tag, &rest[..len], &rest[len..]))
}

fn expect(tag: u8, want: u8) -> Result<(), CryptError> {
    if tag == want {
        Ok(())
    } else {
        Err(CryptError::BadKey("not an RSA public key"))
    }
}

/// An RSA public key (`KeyFactory.getInstance("RSA").generatePublic`).
#[derive(Clone, PartialEq, Eq)]
pub struct RsaPublicKey {
    modulus: BigUint,
    exponent: BigUint,
    /// The modulus length in bytes.
    size: usize,
}

impl std::fmt::Debug for RsaPublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RsaPublicKey({} bits)", self.modulus.bits())
    }
}

impl RsaPublicKey {
    /// `CryptManager.decodePublicKey`: an X.509 `SubjectPublicKeyInfo`.
    pub fn from_der(encoded: &[u8]) -> Result<Self, CryptError> {
        let (tag, info, _) = der(encoded)?;
        expect(tag, 0x30)?;
        let (tag, algorithm, rest) = der(info)?;
        expect(tag, 0x30)?;
        let (tag, oid, _) = der(algorithm)?;
        expect(tag, 0x06)?;
        if oid != RSA_ENCRYPTION {
            return Err(CryptError::BadKey("not an RSA public key"));
        }
        let (tag, bits, _) = der(rest)?;
        expect(tag, 0x03)?;
        let (&unused, key) = bits.split_first().ok_or(CryptError::BadKey("truncated"))?;
        if unused != 0 {
            return Err(CryptError::BadKey("bad bit string"));
        }
        let (tag, key, _) = der(key)?;
        expect(tag, 0x30)?;
        let (tag, modulus, rest) = der(key)?;
        expect(tag, 0x02)?;
        let (tag, exponent, _) = der(rest)?;
        expect(tag, 0x02)?;
        let modulus = BigUint::from_bytes_be(modulus);
        let exponent = BigUint::from_bytes_be(exponent);
        let size = modulus.bits().div_ceil(8) as usize;
        if size < 64 || exponent.bits() < 2 {
            return Err(CryptError::BadKey("key too small"));
        }
        Ok(RsaPublicKey {
            modulus,
            exponent,
            size,
        })
    }

    /// `CryptManager.encryptData`: `RSA/ECB/PKCS1Padding`, block type 2
    /// with random non-zero padding.
    pub fn encrypt(&self, data: &[u8]) -> Result<Vec<u8>, CryptError> {
        self.encrypt_with(data, random_bytes)
    }

    fn encrypt_with(
        &self,
        data: &[u8],
        mut random: impl FnMut(&mut [u8]) -> Result<(), CryptError>,
    ) -> Result<Vec<u8>, CryptError> {
        let k = self.size;
        if data.len() + 11 > k {
            return Err(CryptError::TooLong(k - 11));
        }
        // 00 02 PS 00 M
        let mut block = vec![0u8; k];
        block[1] = 2;
        let padding = &mut block[2..k - data.len() - 1];
        random(padding)?;
        for b in padding.iter_mut() {
            while *b == 0 {
                let mut one = [0u8; 1];
                random(&mut one)?;
                *b = one[0];
            }
        }
        block[k - data.len()..].copy_from_slice(data);
        let c = BigUint::from_bytes_be(&block).modpow(&self.exponent, &self.modulus);
        let bytes = c.to_bytes_be();
        let mut out = vec![0u8; k - bytes.len()];
        out.extend_from_slice(&bytes);
        Ok(out)
    }

    /// `Signature.getInstance("SHA1withRSA")` verifying `signature` over
    /// `data` (authlib's `Property.isSignatureValid`): PKCS #1 v1.5, block
    /// type 1, with SHA-1's `DigestInfo`. A signature that is not exactly
    /// the modulus long, or not below it, is refused as the JDK refuses it.
    pub fn verify_sha1_with_rsa(&self, data: &[u8], signature: &[u8]) -> bool {
        let k = self.size;
        let t_len = SHA1_DIGEST_INFO.len() + 20;
        if signature.len() != k || k < t_len + 11 {
            return false;
        }
        let s = BigUint::from_bytes_be(signature);
        if s >= self.modulus {
            return false;
        }
        let m = s.modpow(&self.exponent, &self.modulus).to_bytes_be();
        let mut em = vec![0u8; k - m.len()];
        em.extend_from_slice(&m);
        em == sha1_signature_block(k, data)
    }
}

/// `DigestInfo` for SHA-1 before the 20-byte hash: `SEQUENCE {
/// SEQUENCE { OID 1.3.14.3.2.26, NULL }, OCTET STRING (20) }`.
const SHA1_DIGEST_INFO: [u8; 15] = [
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];

/// The encoded block a `SHA1withRSA` signature of `data` opens to:
/// `00 01 FF… 00 DigestInfo hash`, `k` bytes long.
fn sha1_signature_block(k: usize, data: &[u8]) -> Vec<u8> {
    let mut hash = Sha1::new();
    hash.update(data);
    let digest = hash.finish();
    let t_len = SHA1_DIGEST_INFO.len() + digest.len();
    let mut block = vec![0xffu8; k];
    block[0] = 0;
    block[1] = 1;
    block[k - t_len - 1] = 0;
    block[k - t_len..k - digest.len()].copy_from_slice(&SHA1_DIGEST_INFO);
    block[k - digest.len()..].copy_from_slice(&digest);
    block
}

// --- AES-128 / CFB-8 -------------------------------------------------------

/// The AES S-box, built from the multiplicative inverse in GF(2^8) and the
/// affine map.
const SBOX: [u8; 256] = {
    let mut sbox = [0u8; 256];
    let mut p: u8 = 1;
    let mut q: u8 = 1;
    loop {
        // p · 3
        p = p ^ (p << 1) ^ if p & 0x80 != 0 { 0x1b } else { 0 };
        // q / 3
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        sbox[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    sbox
};

const fn xtime(x: u8) -> u8 {
    (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 }
}

/// AES-128, encryption only (CFB uses the forward cipher both ways).
#[derive(Clone)]
struct Aes128 {
    round_keys: [[u8; 16]; 11],
    /// AES-NI is available.
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    hardware: bool,
}

impl Aes128 {
    fn new(key: &[u8; 16]) -> Self {
        let mut round_keys = [[0u8; 16]; 11];
        round_keys[0] = *key;
        let mut rcon = 1u8;
        for i in 1..11 {
            let prev = round_keys[i - 1];
            // w[4i] = w[4i - 4] ^ SubWord(RotWord(w[4i - 1])) ^ Rcon, and
            // each next word is the one before it ^ w[j - 4].
            let mut word = [prev[13], prev[14], prev[15], prev[12]].map(|b| SBOX[b as usize]);
            word[0] ^= rcon;
            rcon = xtime(rcon);
            let mut next = [0u8; 16];
            let olds = prev.as_chunks::<4>().0;
            for (chunk, old) in next.as_chunks_mut::<4>().0.iter_mut().zip(olds) {
                for ((b, w), o) in chunk.iter_mut().zip(&mut word).zip(old) {
                    *w ^= o;
                    *b = *w;
                }
            }
            round_keys[i] = next;
        }
        Aes128 {
            round_keys,
            hardware: hardware_aes(),
        }
    }

    fn encrypt_block(&self, block: &mut [u8; 16]) {
        let k = &self.round_keys;
        xor16(block, &k[0]);
        for key in &k[1..10] {
            sub_bytes_shift_rows(block);
            mix_columns(block);
            xor16(block, key);
        }
        sub_bytes_shift_rows(block);
        xor16(block, &k[10]);
    }
}

#[cfg(target_arch = "x86_64")]
fn hardware_aes() -> bool {
    std::arch::is_x86_feature_detected!("aes")
}

#[cfg(not(target_arch = "x86_64"))]
fn hardware_aes() -> bool {
    false
}

fn xor16(block: &mut [u8; 16], key: &[u8; 16]) {
    for (b, k) in block.iter_mut().zip(key) {
        *b ^= k;
    }
}

/// SubBytes and ShiftRows (the state is column-major).
fn sub_bytes_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[r + 4 * c] = SBOX[t[r + 4 * ((c + r) % 4)] as usize];
        }
    }
}

fn mix_columns(s: &mut [u8; 16]) {
    for col in s.as_chunks_mut::<4>().0 {
        let [a0, a1, a2, a3] = *col;
        let all = a0 ^ a1 ^ a2 ^ a3;
        col[0] = a0 ^ all ^ xtime(a0 ^ a1);
        col[1] = a1 ^ all ^ xtime(a1 ^ a2);
        col[2] = a2 ^ all ^ xtime(a2 ^ a3);
        col[3] = a3 ^ all ^ xtime(a3 ^ a0);
    }
}

#[cfg(target_arch = "x86_64")]
mod aes_ni {
    use std::arch::x86_64::*;

    /// CFB-8 over `data` with the AES instructions.
    ///
    /// # Safety
    /// The CPU must support AES-NI.
    #[target_feature(enable = "aes")]
    pub(super) unsafe fn cfb8(
        round_keys: &[[u8; 16]; 11],
        register: &mut [u8; 16],
        data: &mut [u8],
        decrypt: bool,
    ) {
        // SAFETY: the caller has checked for AES-NI (`# Safety`), which
        // every intrinsic here needs; the loads and stores are the
        // unaligned kind, on 16-byte arrays.
        unsafe {
            let mut k = [_mm_setzero_si128(); 11];
            for (dst, src) in k.iter_mut().zip(round_keys) {
                *dst = _mm_loadu_si128(src.as_ptr() as *const __m128i);
            }
            let mut r = _mm_loadu_si128(register.as_ptr() as *const __m128i);
            for b in data.iter_mut() {
                let mut s = _mm_xor_si128(r, k[0]);
                for key in &k[1..10] {
                    s = _mm_aesenc_si128(s, *key);
                }
                s = _mm_aesenclast_si128(s, k[10]);
                let input = *b;
                let output = input ^ _mm_cvtsi128_si32(s) as u8;
                *b = output;
                let fed = if decrypt { input } else { output };
                // Shift the register one byte and append the ciphertext byte.
                r = _mm_or_si128(
                    _mm_srli_si128::<1>(r),
                    _mm_slli_si128::<15>(_mm_cvtsi32_si128(i32::from(fed))),
                );
            }
            _mm_storeu_si128(register.as_mut_ptr() as *mut __m128i, r);
        }
    }
}

/// `Cipher.getInstance("AES/CFB8/NoPadding")` initialised with the shared
/// secret as both key and IV (`CryptManager.func_151229_a`). One instance
/// per direction.
#[derive(Clone)]
pub struct Cfb8 {
    aes: Aes128,
    register: [u8; 16],
}

impl std::fmt::Debug for Cfb8 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cfb8 { .. }")
    }
}

impl Cfb8 {
    /// `func_151229_a(mode, key)`: the key doubles as the IV.
    pub fn new(key: &[u8; 16]) -> Self {
        Self::with_iv(key, key)
    }

    fn with_iv(key: &[u8; 16], iv: &[u8; 16]) -> Self {
        Cfb8 {
            aes: Aes128::new(key),
            register: *iv,
        }
    }

    /// `Cipher.update` in `ENCRYPT_MODE`, in place.
    pub fn encrypt(&mut self, data: &mut [u8]) {
        self.run(data, false);
    }

    /// `Cipher.update` in `DECRYPT_MODE`, in place.
    pub fn decrypt(&mut self, data: &mut [u8]) {
        self.run(data, true);
    }

    fn run(&mut self, data: &mut [u8], decrypt: bool) {
        #[cfg(target_arch = "x86_64")]
        if self.aes.hardware {
            // SAFETY: `hardware` is only set when the CPU has AES-NI.
            unsafe { aes_ni::cfb8(&self.aes.round_keys, &mut self.register, data, decrypt) };
            return;
        }
        for b in data.iter_mut() {
            let mut stream = self.register;
            self.aes.encrypt_block(&mut stream);
            let input = *b;
            let output = input ^ stream[0];
            *b = output;
            self.register.copy_within(1.., 0);
            self.register[15] = if decrypt { input } else { output };
        }
    }
}

/// `NettyEncryptingDecoder`: decrypts what is read through it.
pub struct CipherReader<R> {
    inner: R,
    cipher: Cfb8,
}

impl<R> CipherReader<R> {
    pub fn new(inner: R, cipher: Cfb8) -> Self {
        CipherReader { inner, cipher }
    }

    /// The stream and the cipher, to carry on from where they are.
    pub fn into_parts(self) -> (R, Cfb8) {
        (self.inner, self.cipher)
    }
}

impl<R: Read> Read for CipherReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.cipher.decrypt(&mut buf[..n]);
        Ok(n)
    }
}

/// `NettyEncryptingEncoder`: encrypts what is written through it.
pub struct CipherWriter<W> {
    inner: W,
    cipher: Cfb8,
    scratch: Vec<u8>,
}

impl<W> CipherWriter<W> {
    pub fn new(inner: W, cipher: Cfb8) -> Self {
        CipherWriter {
            inner,
            cipher,
            scratch: Vec::new(),
        }
    }
}

impl<W: Write> Write for CipherWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // The cipher has moved past every byte once they are encrypted, so
        // all of them must go out.
        self.scratch.clear();
        self.scratch.extend_from_slice(buf);
        self.cipher.encrypt(&mut self.scratch);
        self.inner.write_all(&self.scratch)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn to_hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sha1(data: &[u8]) -> String {
        let mut s = Sha1::new();
        s.update(data);
        to_hex(&s.finish())
    }

    #[test]
    fn sha1_matches_the_fips_vectors() {
        assert_eq!(sha1(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // Fed in uneven pieces.
        let mut s = Sha1::new();
        for chunk in vec![b'a'; 1_000_000].chunks(997) {
            s.update(chunk);
        }
        assert_eq!(
            to_hex(&s.finish()),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }

    #[test]
    fn digests_print_as_java_big_integers() {
        // The examples Minecraft's protocol documentation gives.
        let hash = |name: &str| {
            let mut s = Sha1::new();
            s.update(name.as_bytes());
            java_hex_digest(&s.finish())
        };
        assert_eq!(hash("Notch"), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(hash("jeb_"), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
        assert_eq!(hash("simon"), "88e16a1019277b15d58faf0541e11910eb756f6");
        assert_eq!(java_hex_digest(&[0, 0]), "0");
        assert_eq!(java_hex_digest(&[0xff, 0xff]), "-1");
        assert_eq!(java_hex_digest(&[0x80, 0x00]), "-8000");
    }

    #[test]
    fn the_server_hash_covers_id_secret_and_key_in_order() {
        let mut s = Sha1::new();
        s.update(b"ab?");
        s.update(&[1, 2]);
        s.update(&[3]);
        assert_eq!(
            server_id_hash("ab\u{263A}", &[3], &[1, 2]),
            java_hex_digest(&s.finish())
        );
    }

    #[test]
    fn the_sbox_is_the_aes_one() {
        assert_eq!(SBOX[0x00], 0x63);
        assert_eq!(SBOX[0x01], 0x7c);
        assert_eq!(SBOX[0x53], 0xed);
        assert_eq!(SBOX[0xff], 0x16);
    }

    #[test]
    fn aes_matches_fips_197() {
        let key: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let mut block: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
        Aes128::new(&key).encrypt_block(&mut block);
        assert_eq!(to_hex(&block), "69c4e0d86a7b0430d8cdb78070b4c55a");
    }

    /// NIST SP 800-38A F.3.7 / F.3.8 (CFB8-AES128), through both the
    /// hardware and the table implementation.
    #[test]
    fn cfb8_matches_sp_800_38a() {
        let key: [u8; 16] = hex("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let plain = hex("6bc1bee22e409f96e93d7e117393172aae2d");
        let cipher = hex("3b79424c9c0dd436bace9e0ed4586a4f32b9");
        for hardware in [false, true] {
            if hardware && !hardware_aes() {
                continue;
            }
            let fresh = || {
                let mut c = Cfb8::with_iv(&key, &iv);
                c.aes.hardware = hardware;
                c
            };
            let mut data = plain.clone();
            let mut enc = fresh();
            // In uneven pieces: the stream does not care where calls split.
            let (a, b) = data.split_at_mut(5);
            enc.encrypt(a);
            enc.encrypt(b);
            assert_eq!(data, cipher, "encrypt, hardware {hardware}");
            let mut dec = fresh();
            dec.decrypt(&mut data);
            assert_eq!(data, plain, "decrypt, hardware {hardware}");
        }
    }

    /// A 1024-bit key made for these tests (`openssl genpkey`), as servers
    /// make theirs (`CryptManager.createNewKeyPair`).
    const TEST_KEY_DER: &str = "30819f300d06092a864886f70d010101050003818d0030818902818100bf7e4be762d122173a528e4a603c39555c077e58ca0b0258715a6b144670ec395e5734957ec0c1ca8655293725b23065485518ffeece33f56e063e4b0e95968455b2433ed0e0702bef2b66b0aa0f8593b7e19c42f86d1e207e2d6769d8fe81c48c675f2b47a9979ee0f5bfc9735762d9d470da7b81d807f0174c37d8e34c44290203010001";
    pub(crate) const TEST_KEY_PRIVATE_EXPONENT: &str = "6af8a06a37976015ddacb473f3e2709cb076372c5e615c040ffe5486d4facbdb184a5ac39035198c8b12139e0cdec78e2ca3ecfd3b67d13aaf25a9b2c008ec353399b1fc4ca5f73364b2cdacf0ce3016662274351125b6884c2ca340fc4fd8bcbecaae5912996ca0e3f45429ea02d135edfda947c85e114d56f93c202afbfb21";

    /// What the server does with the response (`CryptManager.decryptData`).
    pub(crate) fn test_key_decrypt(key: &RsaPublicKey, block: &[u8]) -> Vec<u8> {
        let d = BigUint::parse_bytes(TEST_KEY_PRIVATE_EXPONENT.as_bytes(), 16).unwrap();
        let m = BigUint::from_bytes_be(block).modpow(&d, &key.modulus);
        let mut em = vec![0u8; key.size - m.to_bytes_be().len()];
        em.extend(m.to_bytes_be());
        assert_eq!(&em[..2], &[0, 2], "block type 2");
        let sep = em[2..].iter().position(|&b| b == 0).unwrap() + 2;
        assert!(sep >= 10, "at least eight bytes of padding");
        assert!(em[2..sep].iter().all(|&b| b != 0));
        em[sep + 1..].to_vec()
    }

    pub(crate) fn test_key() -> (Vec<u8>, RsaPublicKey) {
        let der = hex(TEST_KEY_DER);
        let key = RsaPublicKey::from_der(&der).unwrap();
        (der, key)
    }

    #[test]
    fn rsa_keys_decode_and_encrypt_with_pkcs1_padding() {
        let (_, key) = test_key();
        assert_eq!(key.size, 128);
        assert_eq!(key.exponent, BigUint::from(65537u32));
        let secret: Vec<u8> = (1..=16).collect();
        let block = key.encrypt(&secret).unwrap();
        assert_eq!(block.len(), 128);
        assert_eq!(test_key_decrypt(&key, &block), secret);
        // Padding is random: the same data encrypts differently.
        assert_ne!(key.encrypt(&secret).unwrap(), block);
        // Zero padding bytes are drawn again.
        let mut calls = 0;
        let block = key
            .encrypt_with(&[7, 7, 7, 7], |buf| {
                calls += 1;
                buf.fill(if calls == 1 { 0 } else { 0x5a });
                Ok(())
            })
            .unwrap();
        assert_eq!(test_key_decrypt(&key, &block), [7, 7, 7, 7]);
        assert!(matches!(
            key.encrypt(&[0; 118]),
            Err(CryptError::TooLong(117))
        ));
    }

    /// `SHA1withRSA` signing with the test key's private exponent, as the
    /// session service signs a profile's `textures`.
    fn test_key_sign_sha1(key: &RsaPublicKey, data: &[u8]) -> Vec<u8> {
        let d = BigUint::parse_bytes(TEST_KEY_PRIVATE_EXPONENT.as_bytes(), 16).unwrap();
        let block = sha1_signature_block(key.size, data);
        let s = BigUint::from_bytes_be(&block).modpow(&d, &key.modulus);
        let mut out = vec![0u8; key.size - s.to_bytes_be().len()];
        out.extend(s.to_bytes_be());
        out
    }

    #[test]
    fn sha1_with_rsa_signatures_verify_only_unchanged() {
        let (_, key) = test_key();
        let data = b"eyJ0aW1lc3RhbXAiOjF9";
        let sig = test_key_sign_sha1(&key, data);
        assert!(key.verify_sha1_with_rsa(data, &sig));
        assert!(!key.verify_sha1_with_rsa(b"eyJ0aW1lc3RhbXAiOjJ9", &sig));
        let mut bad = sig.clone();
        bad[60] ^= 1;
        assert!(!key.verify_sha1_with_rsa(data, &bad));
        // The wrong length, and a value past the modulus.
        assert!(!key.verify_sha1_with_rsa(data, &sig[1..]));
        assert!(!key.verify_sha1_with_rsa(data, &[]));
        assert!(!key.verify_sha1_with_rsa(data, &[0xff; 128]));
        // The block opens to 00 01 FF… 00 DigestInfo hash.
        let block = sha1_signature_block(128, data);
        assert_eq!(&block[..3], &[0, 1, 0xff]);
        assert_eq!(block[128 - 36], 0);
        assert_eq!(&block[128 - 35..128 - 20], &SHA1_DIGEST_INFO);
    }

    #[test]
    fn malformed_keys_are_refused() {
        let der = hex(TEST_KEY_DER);
        assert!(RsaPublicKey::from_der(&der[..40]).is_err());
        assert!(RsaPublicKey::from_der(&[]).is_err());
        let mut other = der.clone();
        other[13] ^= 1; // the algorithm identifier
        assert!(RsaPublicKey::from_der(&other).is_err());
    }

    #[test]
    fn cipher_streams_round_trip() {
        let key = [9u8; 16];
        let mut wire = Vec::new();
        {
            let mut w = CipherWriter::new(&mut wire, Cfb8::new(&key));
            w.write_all(b"hello ").unwrap();
            w.write_all(b"encrypted world").unwrap();
            w.flush().unwrap();
        }
        assert_ne!(&wire[..], b"hello encrypted world");
        let mut r = CipherReader::new(&wire[..], Cfb8::new(&key));
        let mut first = [0u8; 4];
        r.read_exact(&mut first).unwrap();
        let (rest_stream, cipher) = r.into_parts();
        let mut rest = Vec::new();
        CipherReader::new(rest_stream, cipher)
            .read_to_end(&mut rest)
            .unwrap();
        assert_eq!([&first[..], &rest[..]].concat(), b"hello encrypted world");
    }
}
